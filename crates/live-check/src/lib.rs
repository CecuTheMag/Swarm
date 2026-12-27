//! Checks a running Рояк from outside, the way people use it (spec 0041): its pages
//! answer, every role signs in and may do what it should, every kind of job goes from
//! the form to a right answer through devices that join over the internet, the models are
//! there to download, and a whole computer room can connect from one address.
//!
//! The jobs run in a private network of their own, made for the check and deleted after
//! it, so no volunteer's device and no other network ever sees them. Kinds that need no
//! model are really computed; for those that do, devices stand in for one: what is
//! checked there is everything but the model's own words.
//!
//! What it prints may be public (a CI log, an issue), so it never holds an address, a
//! password or a server's answer in full.

mod jobs;

pub use jobs::KINDS;

use protocol::{
    api::{Me, NetworkView, Role},
    templates::{ai, asr},
};
use reqwest::{Client, Response, StatusCode};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    future::Future,
    sync::Arc,
    time::{Duration, Instant},
};

pub struct Options {
    /// The site, e.g. `https://example.org`.
    pub base: String,
    /// The test accounts, one per role: email and password.
    pub accounts: Vec<(String, String)>,
    /// CPython for WASI, for the jobs that run Python; without it they are skipped.
    pub python: Option<Arc<sim_worker::Python>>,
    /// Whether the site's pages are served here too, not the coordinator alone.
    pub pages: bool,
    /// Connections opened from this one address by the last check; 0 leaves it out.
    pub room: u32,
    /// The longest a job may take.
    pub patience: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Ok(String),
    Skipped(String),
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct Check {
    pub name: String,
    pub outcome: Outcome,
    pub took: Duration,
}

impl Check {
    pub fn failed(&self) -> bool {
        matches!(self.outcome, Outcome::Failed(_))
    }
}

impl std::fmt::Display for Check {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (mark, text) = match &self.outcome {
            Outcome::Ok(t) => ("ok  ", t),
            Outcome::Skipped(t) => ("skip", t),
            Outcome::Failed(t) => ("FAIL", t),
        };
        write!(f, "{mark} {}", self.name)?;
        if !text.is_empty() {
            write!(f, ": {text}")?;
        }
        write!(f, " ({:.1} s)", self.took.as_secs_f32())
    }
}

/// What a check found: its detail, or what is wrong.
type Found = Result<String, String>;

/// How long one request may take.
const TIMEOUT: Duration = Duration::from_secs(20);

/// One visitor: keeps cookies, and says it comes from this site as its pages do.
#[derive(Clone)]
struct Visitor {
    http: Client,
    base: String,
}

impl Visitor {
    fn new(base: &str) -> Self {
        let http = Client::builder()
            .cookie_store(true)
            .timeout(TIMEOUT)
            .user_agent("roiak-live-check")
            .build()
            .expect("an HTTP client");
        Self {
            http,
            base: base.trim_end_matches('/').into(),
        }
    }

    async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Response, String> {
        let mut request = self
            .http
            .request(method, format!("{}{path}", self.base))
            .header("origin", &self.base);
        if let Some(body) = body {
            request = request.json(body);
        }
        request.send().await.map_err(no_answer)
    }

    async fn get(&self, path: &str) -> Result<Response, String> {
        self.send(reqwest::Method::GET, path, None).await
    }

    async fn post(&self, path: &str, body: &Value) -> Result<Response, String> {
        self.send(reqwest::Method::POST, path, Some(body)).await
    }

    async fn read<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        parsed(self.get(path).await?).await
    }
}

/// Why there was no answer, without the address or anything else of the request.
fn no_answer(e: reqwest::Error) -> String {
    if e.is_timeout() {
        "no answer in time".into()
    } else if e.is_connect() {
        "no connection".into()
    } else {
        "the answer broke off".into()
    }
}

/// The body of a good answer; of a bad one, its status and the coordinator's own words.
async fn parsed<T: serde::de::DeserializeOwned>(res: Response) -> Result<T, String> {
    let status = res.status();
    if !status.is_success() {
        let error = res.json::<protocol::ApiError>().await.map(|e| e.error);
        return Err(match error {
            Ok(e) => format!("answered {}: {e}", status.as_u16()),
            Err(_) => format!("answered {}", status.as_u16()),
        });
    }
    res.json()
        .await
        .map_err(|_| "answered something else than expected".into())
}

async fn expect_page(v: &Visitor, path: &str, contains: &str) -> Found {
    let res = v.get(path).await?;
    let status = res.status();
    if status != StatusCode::OK {
        return Err(format!("{path} answered {}, not 200", status.as_u16()));
    }
    let body = res.text().await.map_err(no_answer)?;
    if body.contains(contains) {
        Ok(String::new())
    } else {
        Err(format!("{path} does not contain \"{contains}\""))
    }
}

/// The checks so far; prints each as it ends.
struct Report {
    probe: Visitor,
    checks: Vec<Check>,
    /// The site stopped answering altogether: what follows is not tried.
    gone: bool,
}

impl Report {
    async fn check(&mut self, name: &str, work: impl Future<Output = Found>) -> bool {
        if self.gone {
            self.skip(name, "the site no longer answers");
            return false;
        }
        let began = Instant::now();
        let outcome = match work.await {
            Ok(detail) => Outcome::Ok(detail),
            Err(why) => Outcome::Failed(why),
        };
        let failed = matches!(outcome, Outcome::Failed(_));
        self.push(name, outcome, began.elapsed());
        if failed && self.probe.get("/healthz").await.is_err() {
            self.gone = true;
        }
        !failed
    }

    fn skip(&mut self, name: &str, why: &str) {
        self.push(name, Outcome::Skipped(why.into()), Duration::ZERO);
    }

    fn push(&mut self, name: &str, outcome: Outcome, took: Duration) {
        let check = Check {
            name: name.into(),
            outcome,
            took,
        };
        println!("{check}");
        self.checks.push(check);
    }
}

/// Runs every check and returns them in order.
pub async fn run(o: &Options) -> Vec<Check> {
    let visitor = Visitor::new(&o.base);
    let mut report = Report {
        probe: visitor.clone(),
        checks: Vec::new(),
        gone: false,
    };
    if !report.check("the site answers", reachable(&visitor)).await {
        report.gone = true;
        return report.checks;
    }
    if o.pages {
        for (name, path, contains) in [
            ("home page", "/", "Рояк"),
            ("worker page", "/worker", "Рояк"),
            ("user guide", "/guide", "Ръководство"),
            ("API reference", "/docs/api", ""),
            ("check-it-yourself page", "/verify", ""),
        ] {
            report
                .check(name, expect_page(&visitor, path, contains))
                .await;
        }
    }
    for (name, path, contains) in [
        ("OpenAPI description", "/api/openapi.json", "\"openapi\""),
        ("totals", "/api/stats", "units_decided"),
    ] {
        report
            .check(name, expect_page(&visitor, path, contains))
            .await;
    }
    report
        .check("check-it-yourself sample", sample(&visitor))
        .await;
    let flags = visitor.read::<Value>("/api/flags").await;
    let ai_on = flags.as_ref().is_ok_and(|f| f["ai_jobs"] == json!(true));
    report
        .check("feature flags", async { flags.map(|_| String::new()) })
        .await;
    if ai_on {
        for m in models().iter().filter(|m| !m.test) {
            report
                .check(&format!("model {}", m.id), model_served(&visitor, m))
                .await;
        }
    }

    let owner = sign_ins(o, &mut report).await;
    match owner {
        Some(owner) => jobs::run(o, &owner, ai_on, &mut report).await,
        None => report.skip("jobs of every kind", "no owner's account to run them with"),
    }

    // Last: whatever cuts off many connections would cut off the checks after it.
    if o.room > 0 {
        report
            .check(
                "a computer room behind one address",
                room(&visitor.base, o.room),
            )
            .await;
    }
    report.checks
}

/// Up to three tries, for a server that is just starting.
async fn reachable(v: &Visitor) -> Found {
    let mut last = String::new();
    for wait in [0, 20, 40] {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        match v.get("/healthz").await {
            Ok(r) if r.status() == StatusCode::OK => return Ok(String::new()),
            Ok(r) => last = format!("its health is {}", r.status().as_u16()),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// A unit to recompute exists once the public network finished a suitable job; before
/// that the answer is 404 (spec 0021).
async fn sample(v: &Visitor) -> Found {
    match v.get("/api/audit/sample").await?.status().as_u16() {
        200 => Ok(String::new()),
        404 => Ok("none yet".into()),
        other => Err(format!("answered {other}")),
    }
}

struct ModelFiles {
    id: &'static str,
    /// Only for tests: not served on a real site.
    test: bool,
    files: &'static [ai::ModelFile],
}

/// The models people's jobs use in the browser.
fn models() -> Vec<ModelFiles> {
    let ai = ai::catalog().models.iter().map(|m| ModelFiles {
        id: &m.id,
        test: m.test,
        files: &m.files,
    });
    let asr = asr::catalog().models.iter().map(|m| ModelFiles {
        id: &m.id,
        test: m.test,
        files: &m.files,
    });
    ai.chain(asr).collect()
}

/// Every file of a model is there in its full size, and the small ones are the right
/// ones to the byte. The large ones are not downloaded: that is gigabytes.
async fn model_served(v: &Visitor, model: &ModelFiles) -> Found {
    for ai::ModelFile { path, size, sha256 } in model.files {
        let res = v.get(&format!("/api/models/{}/{path}", model.id)).await?;
        if res.status() != StatusCode::OK {
            return Err(format!("{path} answered {}", res.status().as_u16()));
        }
        if res.content_length().is_some_and(|n| n != *size) {
            return Err(format!("{path} is not {size} bytes long"));
        }
        if *size <= 4 << 20 {
            let bytes = res.bytes().await.map_err(no_answer)?;
            if hex::encode(Sha256::digest(&bytes)) != *sha256 {
                return Err(format!("{path} is not the file of the catalog"));
            }
        }
    }
    Ok(format!("{} files", model.files.len()))
}

/// An account with the second step on (spec 0052): its password is right, but the check has
/// no code to go further with. That is as it should be for the platform's administrator.
const ASKED_FOR_A_CODE: &str = "asked for a code";
const ROLES: [&str; 4] = ["platform admin", "owner", "admin", "viewer"];

/// Signs in with every test account, checks that all four roles are among them and that
/// a viewer cannot start a job. Returns the owner, still signed in.
async fn sign_ins(o: &Options, report: &mut Report) -> Option<Visitor> {
    if o.accounts.is_empty() {
        report.skip("sign-ins", "JURY_ACCOUNTS is not set");
        return None;
    }
    let mut found = BTreeSet::new();
    let mut owner = None;
    for (i, (email, password)) in o.accounts.iter().enumerate() {
        let v = Visitor::new(&o.base);
        let mut roles = Vec::new();
        report
            .check(&format!("sign-in {}", i + 1), async {
                roles = sign_in(&v, email, password).await?;
                Ok(roles.join(", "))
            })
            .await;
        found.extend(roles.iter().copied());
        if owner.is_none() && roles.contains(&"owner") && !roles.contains(&"platform admin") {
            owner = Some(v);
        } else {
            let _ = v.post("/api/auth/logout", &json!({})).await;
        }
    }
    report
        .check("a test account for every role", async {
            let missing: Vec<_> = ROLES
                .iter()
                .filter(|r| !found.contains(*r))
                .filter(|r| **r != ROLES[0] || !found.contains(&ASKED_FOR_A_CODE))
                .copied()
                .collect();
            if missing.is_empty() {
                Ok(String::new())
            } else {
                Err(format!("none is {}", missing.join(", ")))
            }
        })
        .await;
    owner
}

/// The roles of an account, once it is signed in.
async fn sign_in(v: &Visitor, email: &str, password: &str) -> Result<Vec<&'static str>, String> {
    let login = json!({ "email": email, "password": password });
    let res = v.post("/api/auth/login", &login).await?;
    if res.status() == StatusCode::PRECONDITION_REQUIRED {
        return Ok(vec![ASKED_FOR_A_CODE]);
    }
    if res.status() != StatusCode::OK {
        return Err(format!("refused with {}", res.status().as_u16()));
    }
    let me: Me = v.read("/api/me").await?;
    let networks: Vec<NetworkView> = v.read("/api/networks").await?;
    let mut roles = Vec::new();
    if me.is_admin {
        roles.push("platform admin");
    }
    for (role, name) in [
        (Role::Owner, "owner"),
        (Role::Admin, "admin"),
        (Role::Viewer, "viewer"),
    ] {
        // The platform's admins run the public network: that is not a role of its own.
        if networks.iter().any(|n| n.role == role && !n.public) {
            roles.push(name);
        }
    }
    if roles == ["viewer"] {
        // A kind of job that does not exist: nothing would start even if it were let in.
        let id = networks.iter().find(|n| !n.public).map(|n| n.id);
        let path = format!("/api/networks/{}/jobs", id.unwrap_or_default());
        let res = v
            .post(&path, &json!({ "template": "none", "params": {} }))
            .await?;
        if res.status() != StatusCode::FORBIDDEN {
            return Err(format!(
                "a viewer's job was answered {}, not 403",
                res.status().as_u16()
            ));
        }
    }
    if roles.is_empty() {
        return Err("signed in, but has no role anywhere".into());
    }
    Ok(roles)
}

/// A school's computers reach the internet from one address and connect within the same
/// minute. Something in front of the site once took ten connections for an attack and cut
/// the address off for minutes; one visitor checking a few pages is enough to notice.
async fn room(base: &str, connections: u32) -> Found {
    let connect = || async {
        // A client of its own is a connection of its own.
        let one = Visitor::new(base);
        one.get("/healthz")
            .await
            .map(|r| r.status() == StatusCode::OK)
    };
    let opened: Vec<_> = (0..connections)
        .map(|i| async move {
            tokio::time::sleep(Duration::from_millis(400) * i).await;
            matches!(connect().await, Ok(true))
        })
        .collect();
    let answered = futures_util::future::join_all(opened).await;
    // A block may come a little after what set it off.
    tokio::time::sleep(Duration::from_secs(10)).await;
    let after = matches!(connect().await, Ok(true));
    let good = answered.iter().filter(|ok| **ok).count();
    if good == answered.len() && after {
        Ok(format!("{good} connections"))
    } else {
        let first = answered.iter().position(|ok| !ok);
        Err(format!(
            "of {connections} connections from one address {good} were answered{}{}: a router \
             or a firewall in front of the site may be taking a school for an attack",
            first.map_or(String::new(), |i| format!(
                ", the first refused was number {}",
                i + 1
            )),
            if after { "" } else { ", and none 10 s later" },
        ))
    }
}
