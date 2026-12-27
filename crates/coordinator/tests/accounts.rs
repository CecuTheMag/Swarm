//! Safer accounts (spec 0052) over HTTP: the second step at sign-in, the list of
//! sessions, and what an administrator needs before administering.

use coordinator::seal::KeptBytes;
use coordinator::{
    accounts,
    second_step::{self, PERIOD_S},
    state::{Config, State},
};
use protocol::{
    ApiError,
    api::{CreatedInvite, Me, OneTimeLink, RecoveryCodes, SecondStep, SecondStepKey, SessionView},
};
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::OffsetDateTime;

const ADMIN: (&str, &str) = ("admin@swarm.test", "admin password 1");
const ANA: (&str, &str) = ("ana@swarm.test", "member password");

struct Browser {
    http: Client,
    origin: String,
}

impl Browser {
    fn new(origin: &str) -> Self {
        Self::named(origin, "")
    }

    fn named(origin: &str, agent: &str) -> Self {
        Self {
            http: Client::builder()
                .cookie_store(true)
                .user_agent(agent)
                .build()
                .unwrap(),
            origin: origin.to_owned(),
        }
    }

    async fn send(&self, method: Method, path: &str, body: Value) -> reqwest::Response {
        self.http
            .request(method, format!("{}{path}", self.origin))
            .header("origin", &self.origin)
            .json(&body)
            .send()
            .await
            .unwrap()
    }

    async fn post(&self, path: &str, body: Value) -> reqwest::Response {
        self.send(Method::POST, path, body).await
    }

    async fn get(&self, path: &str) -> reqwest::Response {
        self.send(Method::GET, path, Value::Null).await
    }

    async fn login(&self, who: (&str, &str), code: Option<&str>) -> StatusCode {
        let mut body = json!({ "email": who.0, "password": who.1 });
        if let Some(code) = code {
            body["code"] = code.into();
        }
        self.post("/api/auth/login", body).await.status()
    }

    async fn signed_in(&self) -> bool {
        self.get("/api/me").await.status() == StatusCode::OK
    }

    async fn sessions(&self) -> Vec<SessionView> {
        self.get("/api/me/sessions").await.json().await.unwrap()
    }

    /// Switches the second step on, with a code from "the app".
    async fn protect(&self, db: &PgPool, who: (&str, &str)) -> Vec<String> {
        let res = self
            .post("/api/me/second-step", json!({ "password": who.1 }))
            .await;
        assert_eq!(res.status(), StatusCode::OK);
        let key: SecondStepKey = res.json().await.unwrap();
        assert_eq!(key.key.len(), 32);
        // Sealed in the database (spec 0054): longer than the 20 bytes it is.
        let stored: Vec<u8> =
            sqlx::query_scalar("SELECT totp_secret FROM accounts WHERE email = $1")
                .bind(who.0)
                .fetch_one(db)
                .await
                .unwrap();
        assert!(stored.len() > 40, "{} bytes", stored.len());
        let code = app(db, who.0, 0).await;
        let res = self
            .post("/api/me/second-step/on", json!({ "code": code }))
            .await;
        assert_eq!(res.status(), StatusCode::OK);
        res.json::<RecoveryCodes>().await.unwrap().codes
    }
}

/// The authenticator app: the code of the period `ahead` of now, forgetting which was used
/// last, so that a test need not wait half a minute for the next one.
async fn app(db: &PgPool, email: &str, ahead: i64) -> String {
    let KeptBytes(secret) = sqlx::query_scalar(
        "UPDATE accounts SET totp_last_step = NULL WHERE email = $1 RETURNING totp_secret",
    )
    .bind(email)
    .fetch_one(db)
    .await
    .unwrap();
    let step = OffsetDateTime::now_utc().unix_timestamp() / PERIOD_S + ahead;
    format!("{:06}", second_step::totp(&secret, step))
}

async fn serve(db: &PgPool) -> String {
    accounts::ensure_admin(db, ADMIN.0, ADMIN.1).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let app = coordinator::router(State::new(db.clone(), Config::default()));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    origin
}

/// An administrator with the second step on, and a member without.
async fn admin_and_ana(db: &PgPool, origin: &str) -> (Browser, Browser) {
    let admin = Browser::new(origin);
    assert_eq!(admin.login(ADMIN, None).await, StatusCode::OK);
    admin.protect(db, ADMIN).await;
    let res = admin.post("/api/admin/invites", json!({})).await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let invite: CreatedInvite = res.json().await.unwrap();
    let ana = Browser::new(origin);
    let res = ana
        .post(
            &format!("/api/invites/{}", invite.token),
            json!({ "email": ANA.0, "name": "Ана", "password": ANA.1 }),
        )
        .await;
    assert_eq!(res.status(), StatusCode::OK);
    (admin, ana)
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn a_code_is_asked_for_after_the_right_password_and_works_once(db: PgPool) {
    let origin = serve(&db).await;
    let (_, ana) = admin_and_ana(&db, &origin).await;
    let elsewhere = Browser::new(&origin);
    assert_eq!(elsewhere.login(ANA, None).await, StatusCode::OK);

    // A key alone changes nothing yet, and a wrong password gives none.
    let start =
        |password: &'static str| ana.post("/api/me/second-step", json!({ "password": password }));
    assert_eq!(
        start("not hers at all").await.status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(start(ANA.1).await.status(), StatusCode::OK);
    assert_eq!(Browser::new(&origin).login(ANA, None).await, StatusCode::OK);

    let recovery = ana.protect(&db, ANA).await;
    assert_eq!(recovery.len(), 10);
    assert!(ana.signed_in().await);
    assert!(
        !elsewhere.signed_in().await,
        "opened with the password alone"
    );
    assert_eq!(start(ANA.1).await.status(), StatusCode::CONFLICT);

    // Without a code: no session, and a wrong password sounds as it always does.
    let new = Browser::new(&origin);
    assert_eq!(
        new.login(ANA, None).await,
        StatusCode::PRECONDITION_REQUIRED
    );
    assert_eq!(
        new.login(ANA, Some(" ")).await,
        StatusCode::PRECONDITION_REQUIRED
    );
    assert!(!new.signed_in().await);
    let said = |email: &'static str| {
        let new = &new;
        async move {
            let res = new
                .post(
                    "/api/auth/login",
                    json!({ "email": email, "password": "wrong password" }),
                )
                .await;
            (res.status(), res.json::<ApiError>().await.unwrap().error)
        }
    };
    assert_eq!(said(ANA.0).await, said("nobody@swarm.test").await);

    // A code opens one session, not two, and none older than it either.
    let code = app(&db, ANA.0, 0).await;
    let spaced = format!("{} {}", &code[..3], &code[3..]);
    assert_eq!(new.login(ANA, Some(&spaced)).await, StatusCode::OK);
    assert!(new.signed_in().await);
    let thief = Browser::new(&origin);
    assert_eq!(thief.login(ANA, Some(&code)).await, StatusCode::BAD_REQUEST);
    assert!(!thief.signed_in().await);

    // Two sign-ins with one code at the same moment: one of them.
    let code = app(&db, ANA.0, 1).await;
    let (a, b) = (Browser::new(&origin), Browser::new(&origin));
    let mut both = [a.login(ANA, Some(&code)), b.login(ANA, Some(&code))].map(Box::pin);
    let [first, second] = &mut both;
    let (first, second) = tokio::join!(first, second);
    assert_eq!(
        usize::from(first == StatusCode::OK) + usize::from(second == StatusCode::OK),
        1
    );

    // A recovery code, however it is typed, works once too.
    let typed = recovery[0].to_uppercase().replace('-', " ");
    assert_eq!(thief.login(ANA, Some(&typed)).await, StatusCode::OK);
    assert_eq!(
        Browser::new(&origin).login(ANA, Some(&recovery[0])).await,
        StatusCode::BAD_REQUEST
    );
    let state: SecondStep = ana.get("/api/me/second-step").await.json().await.unwrap();
    assert_eq!((state.on, state.recovery_left), (true, 9));
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn guessing_codes_is_stopped_and_a_right_password_does_not_help(db: PgPool) {
    let origin = serve(&db).await;
    let (_, ana) = admin_and_ana(&db, &origin).await;
    let recovery = ana.protect(&db, ANA).await;
    // All at once, so none is counted before the others are let in.
    let guesses = futures_util::future::join_all((0..20).map(|i| {
        let origin = &origin;
        async move {
            Browser::new(origin)
                .login(ANA, Some(&format!("{i:010}")))
                .await
        }
    }))
    .await;
    let checked = guesses
        .iter()
        .filter(|s| **s == StatusCode::BAD_REQUEST)
        .count();
    assert!(checked <= 8, "{checked} guesses were checked: {guesses:?}");

    // Now even a right code waits, however often the password is proved.
    let rename = json!({ "current": ANA.1, "password": ANA.1 });
    assert_eq!(
        ana.post("/api/me/password", rename).await.status(),
        StatusCode::NO_CONTENT
    );
    let new = Browser::new(&origin);
    assert_eq!(
        new.login(ANA, Some(&recovery[0])).await,
        StatusCode::TOO_MANY_REQUESTS
    );
    let off = json!({ "password": ANA.1, "code": recovery[0] });
    assert_eq!(
        ana.post("/api/me/second-step/off", off).await.status(),
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn switching_it_off_and_new_recovery_codes_need_both(db: PgPool) {
    let origin = serve(&db).await;
    let (admin, ana) = admin_and_ana(&db, &origin).await;
    let old = ana.protect(&db, ANA).await;
    for path in ["/api/me/second-step/off", "/api/me/second-step/recovery"] {
        for body in [
            json!({ "password": ANA.1, "code": "000000000" }),
            json!({ "password": "wrong password", "code": old[0] }),
        ] {
            assert_eq!(ana.post(path, body).await.status(), StatusCode::BAD_REQUEST);
        }
    }
    let both = json!({ "password": ANA.1, "code": old[0] });
    let res = ana.post("/api/me/second-step/recovery", both).await;
    assert_eq!(res.status(), StatusCode::OK);
    let new = res.json::<RecoveryCodes>().await.unwrap().codes;
    let both = json!({ "password": ANA.1, "code": old[1] });
    assert_eq!(
        ana.post("/api/me/second-step/off", both).await.status(),
        StatusCode::BAD_REQUEST,
        "an old code"
    );

    // A link for a forgotten password stands in for the password, not for the code.
    let me: Me = ana.get("/api/me").await.json().await.unwrap();
    let res = admin
        .post(
            &format!("/api/admin/accounts/{}/password-link", me.id),
            json!({}),
        )
        .await;
    let link: OneTimeLink = res.json().await.unwrap();
    let res = ana
        .post(
            &format!("/api/password-links/{}", link.token),
            json!({ "password": "another password" }),
        )
        .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert!(!ana.signed_in().await);
    let ana_now = (ANA.0, "another password");
    assert_eq!(
        ana.login(ana_now, None).await,
        StatusCode::PRECONDITION_REQUIRED
    );
    assert_eq!(ana.login(ana_now, Some(&new[0])).await, StatusCode::OK);

    let both = json!({ "password": ana_now.1, "code": new[1] });
    assert_eq!(
        ana.post("/api/me/second-step/off", both).await.status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        Browser::new(&origin).login(ana_now, None).await,
        StatusCode::OK
    );

    // Lost phone, lost codes: the administrator takes it away, and nobody else does.
    ana.protect(&db, ana_now).await;
    let path = format!("/api/admin/accounts/{}/second-step", me.id);
    assert_eq!(
        ana.send(Method::DELETE, &path, Value::Null).await.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        admin
            .send(Method::DELETE, &path, Value::Null)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert!(!ana.signed_in().await);
    assert_eq!(ana.login(ana_now, None).await, StatusCode::OK);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn an_administrator_administers_only_with_the_second_step(db: PgPool) {
    let origin = serve(&db).await;
    let admin = Browser::new(&origin);
    assert_eq!(admin.login(ADMIN, None).await, StatusCode::OK);
    let me: Me = admin.get("/api/me").await.json().await.unwrap();
    assert!(me.is_admin && me.second_step_first);

    // Every address of the platform's administrator, from the API's own description, so
    // that one added later is not forgotten.
    let api: Value = admin.get("/api/openapi.json").await.json().await.unwrap();
    let mut tried = 0;
    for (path, methods) in api["paths"].as_object().unwrap() {
        if !path.starts_with("/api/admin/") {
            continue;
        }
        for method in methods.as_object().unwrap().keys() {
            let method = Method::from_bytes(method.to_uppercase().as_bytes()).unwrap();
            let path = path
                .replace("{program}", &me.id.to_string())
                .replace("{id}", &me.id.to_string())
                .replace("{key}", "ai_jobs");
            let body = match path.rsplit('/').next().unwrap() {
                "decision" => json!({ "approve": true }),
                "ai_jobs" => json!({ "enabled": true }),
                _ => json!({}),
            };
            let res = admin.send(method.clone(), &path, body).await;
            assert_eq!(
                res.status(),
                StatusCode::PRECONDITION_REQUIRED,
                "{method} {path}: {}",
                res.text().await.unwrap()
            );
            tried += 1;
        }
    }
    assert!(tried >= 11, "only {tried} addresses tried");
    // The rest of the console is open.
    let res = admin
        .post("/api/networks", json!({ "name": "Кабинет 1" }))
        .await;
    assert_eq!(res.status(), StatusCode::CREATED);

    admin.protect(&db, ADMIN).await;
    let me: Me = admin.get("/api/me").await.json().await.unwrap();
    assert!(me.second_step && !me.second_step_first);
    assert_eq!(
        admin.get("/api/admin/accounts").await.status(),
        StatusCode::OK
    );

    // The command on the server, for the last administrator.
    assert!(
        !second_step::switch_off_for(&db, "nobody@swarm.test")
            .await
            .unwrap()
    );
    assert!(
        second_step::switch_off_for(&db, "Admin@swarm.test")
            .await
            .unwrap()
    );
    assert!(!admin.signed_in().await);
    assert_eq!(admin.login(ADMIN, None).await, StatusCode::OK);
}

#[sqlx::test(migrator = "coordinator::MIGRATOR")]
async fn sessions_are_listed_and_ended_by_their_owner_only(db: PgPool) {
    let origin = serve(&db).await;
    let (admin, ana) = admin_and_ana(&db, &origin).await;
    let phone = Browser::named(
        &origin,
        "Mozilla/5.0 (Linux; Android 16; K) AppleWebKit/537.36 Chrome/140.0.0.0 Mobile Safari/537.36",
    );
    assert_eq!(phone.login(ANA, None).await, StatusCode::OK);
    let lab = Browser::new(&origin);
    assert_eq!(lab.login(ANA, None).await, StatusCode::OK);

    let list = ana.sessions().await;
    assert_eq!(list.len(), 3);
    assert!(list[0].this && !list[1].this && !list[2].this);
    let on_phone = list
        .iter()
        .find(|s| s.device == "Chrome · Android")
        .unwrap();

    // Nobody else's.
    let path = format!("/api/me/sessions/{}", on_phone.id);
    let end = |who: &Browser| {
        let (http, url, origin) = (who.http.clone(), format!("{origin}{path}"), origin.clone());
        async move {
            let res = http.delete(url).header("origin", origin).send().await;
            res.unwrap().status()
        }
    };
    assert_eq!(end(&admin).await, StatusCode::NOT_FOUND);
    assert_eq!(end(&Browser::new(&origin)).await, StatusCode::UNAUTHORIZED);
    assert!(phone.signed_in().await);
    assert_eq!(end(&ana).await, StatusCode::NO_CONTENT);
    assert!(!phone.signed_in().await);
    assert_eq!(end(&ana).await, StatusCode::NOT_FOUND);

    // A new password leaves only the one it was changed from.
    let change = json!({ "current": ANA.1, "password": "another password" });
    assert_eq!(
        ana.post("/api/me/password", change).await.status(),
        StatusCode::NO_CONTENT
    );
    assert!(!lab.signed_in().await);
    let list = ana.sessions().await;
    assert_eq!(list.len(), 1);
    assert!(list[0].this);
}
