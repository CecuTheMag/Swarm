//! Рояк coordinator: accounts and networks, job API, work-unit scheduling and result
//! aggregation.

pub mod accounts;
pub mod api;
pub mod auth;
pub mod catalog;
pub mod chaos;
pub mod db;
pub mod edits;
pub mod effort;
pub mod flags;
pub mod heal;
pub mod hours;
pub mod journal;
pub mod lab;
#[cfg(unix)]
pub mod limits;
pub mod mcp;
pub mod models;
pub mod networks;
pub mod old_jobs;
pub mod openai;
pub mod openapi;
pub mod own_account;
pub mod privacy;
pub mod ready;
pub mod render;
pub mod retention;
pub mod schools;
pub mod seal;
pub mod second_step;
pub mod speech;
pub mod state;
pub mod team;
pub mod telemetry;
pub mod templates;
pub mod tls;
pub mod transcripts;
pub mod ws;

use axum::{
    Router,
    extract::{DefaultBodyLimit, MatchedPath, Request},
    http::{HeaderValue, StatusCode, header},
    middleware,
    response::Response,
    routing::{get, patch, post},
};
use sqlx::{
    PgPool, Postgres,
    migrate::{MigrateDatabase, Migrator},
    postgres::{PgConnectOptions, PgPoolOptions},
};
pub use state::{AppState, Config, State};
use std::str::FromStr;

pub static MIGRATOR: Migrator = sqlx::migrate!();

pub fn router(state: AppState) -> Router {
    let updates = state.config.agent_updates.clone();
    let runtimes = state.config.runtimes.clone();
    let app = platform_routes()
        .merge(account_routes())
        .merge(network_routes())
        .merge(job_routes())
        .merge(live_routes())
        .merge(large_routes(&state))
        .with_state(state);
    // The native agent's signed updates (spec 0022): files only; the agents check the
    // signature, so serving them needs no trust.
    let app = match updates {
        Some(dir) => app.nest_service("/agent/update", tower_http::services::ServeDir::new(dir)),
        None => app,
    };
    // Runtimes for the agents (spec 0025): files only, checked by their pinned hashes.
    let app = match runtimes {
        Some(dir) => app.nest_service("/runtimes", tower_http::services::ServeDir::new(dir)),
        None => app,
    };
    app.layer(middleware::from_fn(note_refusals))
        .layer(middleware::map_response(security_headers))
}

/// The state of the server, the public catalog and what is the same for everyone.
fn platform_routes() -> Router<AppState> {
    Router::new()
        .route("/healthz", get(api::healthz))
        .route("/api/openapi.json", get(openapi::spec))
        .route("/api/stats", get(api::stats))
        .route("/api/audit/sample", get(api::audit_sample))
        .route("/api/flags", get(flags::states))
        .route("/api/admin/flags", get(flags::list))
        .route("/api/admin/flags/{key}", patch(flags::update))
        // An OpenAI-compatible door for agent harnesses (spec 0027).
        .route("/v1/models", get(openai::models))
        .route("/api/admin/journal", get(journal::platform))
        .route("/api/admin/programs", get(catalog::review_queue))
        .route(
            "/api/admin/programs/{program}/decision",
            post(catalog::decision),
        )
        .route("/api/programs/approved", get(catalog::approved))
        .route("/api/modules/{file}", get(catalog::module_file))
        .route("/api/blobs/{file}", get(catalog::blob_file))
        // Model files of the catalog (spec 0017), checked by their SHA-256 in the browser.
        .route("/api/models/{*path}", get(models::file))
        .route("/api/timetables/example", get(api::example_school))
}

/// Accounts, their sessions and who asks for one (spec 0010).
fn account_routes() -> Router<AppState> {
    Router::new()
        // Accounts (spec 0010).
        .route("/api/auth/login", post(accounts::login))
        .route("/api/auth/logout", post(accounts::logout))
        .route("/api/me", get(accounts::current).patch(own_account::update))
        .route("/api/me/password", post(own_account::change_password))
        .route(
            "/api/me/sign-out-others",
            post(own_account::sign_out_others),
        )
        .route("/api/me/delete", post(own_account::delete))
        .route("/api/me/sessions", get(own_account::sessions))
        .route("/api/me/export", get(privacy::export))
        .route(
            "/api/me/sessions/{id}",
            axum::routing::delete(own_account::end_session),
        )
        .route(
            "/api/me/second-step",
            get(second_step::get).post(second_step::start),
        )
        .route("/api/me/second-step/on", post(second_step::switch_on))
        .route("/api/me/second-step/off", post(second_step::switch_off))
        .route("/api/me/second-step/recovery", post(second_step::new_codes))
        .route(
            "/api/admin/accounts/{id}/second-step",
            axum::routing::delete(second_step::admin_off),
        )
        .route("/api/access-requests", post(own_account::ask))
        .route(
            "/api/password-links/{token}",
            get(own_account::password_link_info).post(own_account::use_password_link),
        )
        .route("/api/admin/access-requests", get(own_account::requests))
        .route(
            "/api/admin/access-requests/{id}",
            axum::routing::delete(own_account::dismiss),
        )
        .route(
            "/api/admin/access-requests/{id}/link",
            post(own_account::answer),
        )
        .route(
            "/api/admin/accounts/{id}/password-link",
            post(own_account::admin_password_link),
        )
        .route(
            "/api/invites/{token}",
            get(accounts::invite_info).post(accounts::accept_invite),
        )
        .route("/api/admin/invites", post(accounts::admin_invite))
        .route("/api/admin/accounts", get(accounts::admin_accounts))
}

/// Networks: their devices, members, keys and programs (spec 0010).
fn network_routes() -> Router<AppState> {
    Router::new()
        .route("/api/networks/{id}/journal", get(journal::network))
        // Networks.
        .route("/api/join/{code}", get(networks::join_info))
        .route("/api/key", get(networks::of_key))
        .route("/api/networks", get(networks::list).post(networks::create))
        .route(
            "/api/networks/{id}",
            get(networks::get)
                .patch(networks::update)
                .delete(networks::delete),
        )
        .route("/api/networks/{id}/devices", get(networks::devices))
        // The Windows installer for a computer room (spec 0051).
        .route("/api/lab-installer", get(lab::info))
        .route("/api/lab-installer/{file}", get(lab::file))
        .route("/api/networks/{id}/ready", get(ready::ready))
        .route("/api/networks/{id}/telemetry", get(telemetry::report))
        .route("/api/networks/{id}/health", get(heal::health))
        .route("/api/networks/{id}/health/summary", post(heal::summary))
        .route(
            "/api/networks/{id}/devices/{device}",
            patch(networks::update_device).delete(networks::remove_device),
        )
        .route("/api/networks/{id}/members", get(networks::members))
        .route(
            "/api/networks/{id}/members/{account}",
            patch(networks::update_member).delete(networks::remove_member),
        )
        .route("/api/networks/{id}/invites", post(networks::invite))
        .route(
            "/api/networks/{id}/keys",
            get(networks::api_keys).post(networks::create_api_key),
        )
        .route(
            "/api/networks/{id}/keys/{key}",
            axum::routing::delete(networks::revoke_api_key),
        )
        .route(
            "/api/networks/{id}/programs/{program}/review",
            post(catalog::ask_review),
        )
        .route("/api/networks/{id}/storage", get(retention::storage))
        // A piece of a recording for speech to text (spec 0036).
        .route("/api/networks/{id}/recordings", post(speech::upload))
}

/// One job or one team run, and what comes out of it.
fn job_routes() -> Router<AppState> {
    Router::new()
        .route("/api/jobs/{id}", get(api::get_job))
        .route("/api/jobs/{id}/cancel", post(api::cancel_job))
        .route("/api/jobs/{id}/image.png", get(api::job_image))
        .route(
            "/api/networks/{id}/jobs/{job}/outputs",
            get(catalog::outputs),
        )
        .route("/api/networks/{id}/jobs/{job}/effort", get(effort::job))
        .route(
            "/api/networks/{id}/jobs/{job}",
            get(networks::get_job)
                .patch(old_jobs::update)
                .delete(old_jobs::delete),
        )
        // A found timetable as a person edited it (spec 0015).
        .route(
            "/api/networks/{id}/jobs/{job}/timetable",
            get(edits::get).put(edits::save).delete(edits::drop),
        )
        .route(
            "/api/networks/{id}/jobs/{job}/transcript",
            get(transcripts::get).put(transcripts::save),
        )
        .route(
            "/api/networks/{id}/jobs/{job}/cancel",
            post(networks::cancel_job),
        )
        // One agent made of many computers (spec 0035).
        .route(
            "/api/networks/{id}/teams",
            post(team::create).get(team::list_runs),
        )
        .route("/api/networks/{id}/teams/{run}", get(team::get_run))
        .route("/api/networks/{id}/teams/{run}/effort", get(effort::run))
        .route(
            "/api/networks/{id}/teams/{run}/cancel",
            post(team::cancel_run),
        )
        .route(
            "/api/networks/{id}/jobs/{job}/accept-unchecked",
            post(networks::accept_unchecked),
        )
        .route(
            "/api/networks/{id}/jobs/{job}/image.png",
            get(networks::job_image),
        )
        .route(
            "/api/networks/{id}/jobs/{job}/pictures",
            get(networks::job_pictures),
        )
        .route(
            "/api/networks/{id}/jobs/{job}/pictures/{index}",
            get(networks::job_picture),
        )
        .route(
            "/api/networks/{id}/jobs/{job}/leaderboard",
            get(networks::leaderboard),
        )
        .route(
            "/api/networks/{id}/jobs/{job}/model.json",
            get(networks::model),
        )
        .route(
            "/api/networks/{id}/jobs/{job}/alignment",
            get(networks::alignment),
        )
}

/// What devices and live views stay connected to, and the chaos panel (spec 0008).
fn live_routes() -> Router<AppState> {
    Router::new()
        .route("/api/chaos/workers/{id}/kill", post(chaos::kill_worker))
        .route("/api/chaos/workers/{id}/cut", post(chaos::cut_off_worker))
        .route("/api/chaos/cheaters", post(chaos::add_cheaters))
        .route(
            "/api/networks/{id}/chaos/workers/{worker}/kill",
            post(chaos::network_kill),
        )
        .route(
            "/api/networks/{id}/chaos/workers/{worker}/cut",
            post(chaos::network_cut_off),
        )
        .route(
            "/api/networks/{id}/chaos/cheaters",
            post(chaos::network_cheaters),
        )
        .route("/ws/worker", get(ws::worker))
        .route("/ws/dashboard", get(ws::dashboard))
        .route("/ws/networks/{id}/live", get(ws::network_live))
        .route("/ws/join/{code}/summary", get(ws::join_summary))
}

/// What takes more than axum's 2 MiB takes it only from someone known (spec 0056).
fn large_routes(state: &AppState) -> Router<AppState> {
    let large = |mib: usize| {
        (
            middleware::from_fn_with_state(state.clone(), auth::known_before_large),
            DefaultBodyLimit::max(mib << 20),
        )
    };
    Router::new()
        // A sequence database of 16 MB comes with its job (spec 0024).
        .route(
            "/api/jobs",
            post(api::create_job).get(api::list_jobs).layer(large(24)),
        )
        .route(
            "/v1/chat/completions",
            post(openai::chat_completions).layer(large(4)),
        )
        // The harness's tests on the swarm (spec 0027, layer 2): MCP with JSON answers and
        // no session, so POST only; GET (a stream) and DELETE (a session) get 405.
        .route("/v1/mcp", post(mcp::post).layer(large(4)))
        // A program job may carry 16 MiB of inputs, as base64 (spec 0012).
        .route(
            "/api/networks/{id}/jobs",
            get(networks::jobs)
                .post(networks::create_job)
                .layer(large(24)),
        )
        // Programs (spec 0012); a module of 4 MiB, as base64.
        .route(
            "/api/networks/{id}/programs",
            get(catalog::list).post(catalog::create).layer(large(6)),
        )
        // Schools for timetables (spec 0014), of at most 2 MiB as JSON.
        .route(
            "/api/networks/{id}/schools",
            get(schools::list).post(schools::create).layer(large(3)),
        )
        .route(
            "/api/networks/{id}/schools/{school}",
            get(schools::get)
                .put(schools::save)
                .delete(schools::delete)
                .layer(large(3)),
        )
}

/// Writes in the log what was asked for and refused, so that someone trying doors is seen
/// (spec 0059): the route as the server names it, never the address with what is in it.
async fn note_refusals(request: Request, next: middleware::Next) -> Response {
    let method = request.method().clone();
    let route = request.extensions().get::<MatchedPath>().cloned();
    let response = next.run(request).await;
    let status = response.status();
    if matches!(
        status,
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS
    ) {
        let route = route.as_ref().map_or("", MatchedPath::as_str);
        tracing::info!(status = status.as_u16(), %method, route, "refused");
    }
    response
}

/// What every response says about itself (spec 0016). The coordinator serves JSON,
/// images and downloads, never pages: none of it may run as a page, be framed by one,
/// be sniffed into a script, or tell another site where it was linked from.
async fn security_headers(mut response: Response) -> Response {
    let headers = response.headers_mut();
    for (name, value) in [
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; frame-ancestors 'none'",
        ),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::REFERRER_POLICY, "no-referrer"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    // What does not say otherwise is somebody's: the next person at a shared computer must
    // not find it in the browser (spec 0059).
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    response
}

/// Writes the units each device decided to the database every few seconds, rather than
/// one update per unit (spec 0010).
pub fn spawn_device_counts(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(5));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let counts = state.take_device_units();
            if let Err(e) = db::add_device_units(&state.db, &counts).await {
                tracing::error!(error = %e, "failed to record device units");
                state.return_device_units(counts);
            }
        }
    })
}

/// Returns expired leases to the queue every `reap_interval` (spec 0002), and records the
/// departures the database missed (spec 0069). Several
/// coordinators may run it at once.
pub fn spawn_reaper(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(state.config.reap_interval);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match db::retrying(|| db::reap_expired(&state.db, &state.config)).await {
                Ok(released) => {
                    if released.leases > 0 {
                        tracing::info!(released = released.leases, "reaped expired leases");
                    }
                    ws::after_release(&state, released).await;
                }
                Err(e) => tracing::error!(error = %e, "reaping expired leases failed"),
            }
            ws::record_departures(&state).await;
        }
    })
}

/// How long a finished job keeps each device's copy of its results ([`db::compact_finished`]).
pub const KEEP_COPIES: std::time::Duration = std::time::Duration::from_secs(7 * 86_400);

/// Hourly: thins the finished jobs of networks that chose to ([`retention`]), and clears
/// the copies of results of jobs finished over a week ago: the render
/// demos kept every device's copy of every tile (7 GB of a 10 GB database in December).
pub fn spawn_compactor(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(3600));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match db::compact_finished(&state.db, KEEP_COPIES).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(cleared = n, "cleared finished jobs' copies of results"),
                Err(e) => tracing::error!(error = %e, "clearing finished jobs' copies failed"),
            }
            // The periods of the privacy page (spec 0055).
            match privacy::forget_expired(&state.db).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(rows = n, "deleted what is past its period"),
                Err(e) => tracing::error!(error = %e, "deleting what is past its period failed"),
            }
            // Only in networks whose owner asked for it (spec 0039).
            match retention::thin_finished(&state.db).await {
                Ok((done, jobs)) => {
                    for job in jobs {
                        state.renders.forget(job).await;
                    }
                    if done.jobs > 0 {
                        tracing::info!(
                            jobs = done.jobs,
                            units = done.units,
                            "deleted finished jobs' parts"
                        );
                    }
                }
                Err(e) => tracing::error!(error = %e, "deleting finished jobs' parts failed"),
            }
        }
    })
}

/// Seals what was stored before the server had a key, or with an older one (spec 0054).
pub fn spawn_sealer(state: AppState, keys: seal::Keys) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        match seal::seal_rest(&state.db, &keys).await {
            Ok(0) => {}
            Ok(n) => tracing::info!(values = n, "sealed private data that was stored open"),
            Err(e) => {
                tracing::error!(error = %e, "sealing private data stopped; it goes on at the next start")
            }
        }
    })
}

/// Deletes the sound of finished transcripts within a minute (spec 0036), and of pieces
/// that no job used for an hour.
pub fn spawn_recordings_cleaner(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match speech::delete_unneeded(&state.db, speech::UNUSED_FOR).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(pieces = n, "deleted recordings no job needs"),
                Err(e) => tracing::error!(error = %e, "deleting recordings failed"),
            }
        }
    })
}

/// Announces decided units to dashboards in batches (see [`State::flush_progress`]).
pub fn spawn_progress(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(state::PROGRESS_INTERVAL);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            state.flush_progress();
        }
    })
}

/// Connects to PostgreSQL, creating the database if needed, and applies
/// pending migrations.
pub async fn connect(database_url: &str) -> anyhow::Result<PgPool> {
    if !Postgres::database_exists(database_url).await? {
        Postgres::create_database(database_url).await?;
    }
    // Every query is short; compiling one with JIT costs more than running it.
    //
    // Commits do not wait for the disk. Each decided unit updates its job's row, so with
    // waiting, a job's completions would go one at a time at the disk's flush rate. A
    // crash of PostgreSQL (not of the coordinator) may lose the last fraction of a
    // second of results, never consistency: their leases expire and the units are
    // computed again. Creating a job still waits (`create_job`).
    let options = PgConnectOptions::from_str(database_url)?
        .options([("jit", "off"), ("synchronous_commit", "off")]);
    let db = PgPoolOptions::new()
        .max_connections(20)
        .connect_with(options)
        .await?;
    MIGRATOR.run(&db).await?;
    Ok(db)
}
