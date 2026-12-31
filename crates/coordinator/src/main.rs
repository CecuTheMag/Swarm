use anyhow::Context;
use coordinator::{Config, State};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let args: Vec<String> = std::env::args().collect();
    // `coordinator tls-init DIR [--owner UID:GID] NAME=HOST,HOST ...`: the private CA and
    // the server's certificates (spec 0023). Needs no database.
    if args.get(1).map(String::as_str) == Some("tls-init") {
        return tls_init(&args[2..]);
    }

    #[cfg(unix)]
    match coordinator::limits::raise_open_files() {
        Ok(limit) => tracing::info!(limit, "open files, connections among them"),
        Err(e) => tracing::warn!(%e, "the limit on open files stays as it was"),
    }

    let database_url = std::env::var("DATABASE_URL").context("DATABASE_URL is not set")?;
    let addr = std::env::var("COORDINATOR_ADDR").unwrap_or_else(|_| "127.0.0.1:7700".into());
    let socket_addr: std::net::SocketAddr = addr
        .parse()
        .with_context(|| format!("COORDINATOR_ADDR {addr:?} is not an address and port"))?;
    let tls = tls_files()?;
    // Before anything else, so a coordinator that would serve plain HTTP to the network
    // stops at once (spec 0023).
    match coordinator::tls::plaintext_allowed(
        socket_addr,
        tls.is_some(),
        std::env::var("SWARM_ALLOW_PLAINTEXT").is_ok_and(|v| v == "1"),
    ) {
        Ok(true) => tracing::warn!(
            %addr,
            "SWARM_ALLOW_PLAINTEXT: serving plain HTTP off loopback; anyone on the network \
             can read and change this traffic"
        ),
        Ok(false) => {}
        Err(refusal) => anyhow::bail!(refusal),
    }
    let tls_config = tls
        .as_ref()
        .map(coordinator::tls::server_config)
        .transpose()?;

    let db = coordinator::connect(&database_url)
        .await
        .context("connecting to the database")?;

    if let Some(command) = args.get(1)
        && account_command(&db, command, args.get(2)).await?
    {
        return Ok(());
    }
    // Team runs in progress when this coordinator last stopped are not resumed (spec 0035).
    match coordinator::team::fail_interrupted(&db).await {
        Ok(0) => {}
        Ok(n) => tracing::warn!(runs = n, "team runs interrupted by the restart were failed"),
        Err(e) => tracing::error!(error = %e, "could not fail interrupted team runs"),
    }
    let stale = coordinator::db::mark_all_disconnected(&db).await?;
    if stale > 0 {
        tracing::info!(
            stale,
            "devices a previous run left connected are marked gone"
        );
    }
    // Development and tests: SWARM_BOOTSTRAP_ADMIN=email:password.
    if let Ok(spec) = std::env::var("SWARM_BOOTSTRAP_ADMIN")
        && let Some((email, password)) = spec.split_once(':')
    {
        coordinator::accounts::ensure_admin(&db, email, password).await?;
        tracing::info!(%email, "bootstrap admin ready");
    }
    let config = configure(&db, socket_addr, tls.is_some()).await?;
    let data_keys = config.data_keys.clone();
    let state = State::new(db, config);
    if let Some(keys) = data_keys {
        coordinator::spawn_sealer(state.clone(), keys);
    }
    coordinator::spawn_reaper(state.clone());
    coordinator::spawn_compactor(state.clone());
    coordinator::spawn_recordings_cleaner(state.clone());
    coordinator::spawn_progress(state.clone());
    coordinator::spawn_device_counts(state.clone());
    let app = coordinator::router(state);

    let listener = tokio::net::TcpListener::bind(socket_addr)
        .await
        .with_context(|| format!("binding {addr}"))?;
    match tls_config {
        Some(config) => {
            tracing::info!("coordinator listening on {addr} (TLS 1.3)");
            let listener = coordinator::tls::TlsListener::new(listener, config)?;
            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await?;
        }
        None => {
            tracing::info!("coordinator listening on {addr}");
            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await?;
        }
    }
    Ok(())
}

/// Runs `coordinator COMMAND EMAIL`, on the server, about one account; false when there is
/// no such command.
async fn account_command(
    db: &sqlx::PgPool,
    command: &str,
    email: Option<&String>,
) -> anyhow::Result<bool> {
    let email = || email.with_context(|| format!("usage: coordinator {command} EMAIL"));
    match command {
        // `coordinator admin-create EMAIL`: a platform admin with a new random password,
        // printed once (spec 0010). Run on the server, so the password never leaves it.
        "admin-create" => {
            let email = email()?;
            let password = &coordinator::auth::random_token()[..20];
            coordinator::accounts::ensure_admin(db, email, password).await?;
            println!("Admin {email} can sign in with the password: {password}");
        }
        // `coordinator password-reset EMAIL`: a new random password for an existing account of
        // any role, printed once; its sessions end.
        "password-reset" => {
            let email = email()?;
            let password = &coordinator::auth::random_token()[..20];
            if !coordinator::accounts::reset_password(db, email, password).await? {
                anyhow::bail!("no account {email}");
            }
            println!("{email} can sign in with the password: {password}");
        }
        // `coordinator second-step-off EMAIL`: for an administrator who lost the phone and the
        // recovery codes. Its sessions end; the password stays.
        "second-step-off" => {
            let email = email()?;
            if !coordinator::second_step::switch_off_for(db, email).await? {
                anyhow::bail!("no account {email}");
            }
            println!("{email} signs in with the password alone; switch the second step on again");
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// The settings from the environment, checked against the database and the address served.
async fn configure(
    db: &sqlx::PgPool,
    socket_addr: std::net::SocketAddr,
    tls: bool,
) -> anyhow::Result<Config> {
    let mut config = Config::from_env();
    config.data_keys = std::env::var("SWARM_DATA_KEY")
        .ok()
        .filter(|k| !k.is_empty())
        .map(|k| coordinator::seal::Keys::parse(&k))
        .transpose()
        .map_err(|e| anyhow::anyhow!("SWARM_DATA_KEY: {e}"))?;
    coordinator::seal::check(db, config.data_keys.as_ref()).await?;
    if config.data_keys.is_none() {
        tracing::warn!("no SWARM_DATA_KEY: private data is stored open in the database");
    }
    config.secure_cookies = tls;
    if tls {
        // Cheaters of the chaos panel connect over TLS like any device; they trust the
        // CA that signed this coordinator's certificate, which must name `localhost`.
        match std::env::var_os("SWARM_TLS_CA") {
            Some(path) if socket_addr.ip().is_unspecified() || socket_addr.ip().is_loopback() => {
                config.self_ca = Some(
                    std::fs::read(&path)
                        .with_context(|| format!("reading SWARM_TLS_CA {}", path.display()))?,
                );
                config.self_url = Some(format!("wss://localhost:{}/ws/worker", socket_addr.port()));
            }
            _ => tracing::info!(
                "the chaos panel cannot add cheaters: set SWARM_TLS_CA and serve on all \
                 addresses or loopback"
            ),
        }
    } else {
        config.self_url = self_url(socket_addr);
    }
    match (&config.submit_token, config.open_public) {
        (None, true) => tracing::warn!(
            "SWARM_OPEN_PUBLIC: anyone may start jobs and use the chaos panel on the public \
             network; never on a public address"
        ),
        (None, false) => tracing::info!(
            "no SWARM_SUBMIT_TOKEN: only the public network's admins start jobs on it"
        ),
        (Some(_), _) => {}
    }
    Ok(config)
}

/// `SWARM_TLS_CERT` and `SWARM_TLS_KEY`: both or neither.
fn tls_files() -> anyhow::Result<Option<coordinator::tls::TlsFiles>> {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    match (var("SWARM_TLS_CERT"), var("SWARM_TLS_KEY")) {
        (Some(cert), Some(key)) => Ok(Some(coordinator::tls::TlsFiles {
            cert: cert.into(),
            key: key.into(),
        })),
        (None, None) => Ok(None),
        _ => anyhow::bail!("set both SWARM_TLS_CERT and SWARM_TLS_KEY, or neither"),
    }
}

/// `--owner UID:GID` gives the keys of the certificates after it to that user.
fn tls_init(args: &[String]) -> anyhow::Result<()> {
    const USAGE: &str =
        "usage: coordinator tls-init DIR [--owner UID:GID] NAME=HOST,HOST ... [--owner ...]";
    let mut args = args.iter();
    let dir = args.next().context(USAGE)?;
    let mut owner = None;
    let mut leaves = Vec::new();
    while let Some(arg) = args.next() {
        if arg == "--owner" {
            let spec = args.next().context(USAGE)?;
            let (uid, gid) = spec.split_once(':').context(USAGE)?;
            owner = Some((
                uid.parse().context("--owner: UID is a number")?,
                gid.parse().context("--owner: GID is a number")?,
            ));
        } else {
            let mut leaf = arg
                .parse::<coordinator::tls::Leaf>()
                .map_err(anyhow::Error::msg)?;
            leaf.owner = owner;
            leaves.push(leaf);
        }
    }
    coordinator::tls::init(std::path::Path::new(dir), &leaves)?;
    println!(
        "{dir}/{} and {} certificate(s) ready",
        coordinator::tls::CA_CERT,
        leaves.len()
    );
    Ok(())
}

/// The worker endpoint of this process, as reached from inside it (spec 0008).
fn self_url(mut addr: std::net::SocketAddr) -> Option<String> {
    if addr.ip().is_unspecified() {
        addr.set_ip(std::net::Ipv4Addr::LOCALHOST.into());
    }
    Some(format!("ws://{addr}/ws/worker"))
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c().await.ok();
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("shutting down");
}
