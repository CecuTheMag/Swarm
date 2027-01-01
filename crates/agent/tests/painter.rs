//! Pictures on this computer (spec 0028), against a stand-in for sd-server: what the
//! painter asks, what it returns, a unit called off while it draws; the model's files
//! checked by hash; and, where `SWARM_REAL_LLAMA` is set (CI), the real pinned sd-server
//! fetched and run.

use agent::painter::{self, Painter};
use protocol::templates::img;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn test_model() -> &'static img::Model {
    img::model("test-sketch").unwrap()
}

fn unit(model: &str) -> Value {
    json!({"model": model, "index": 3, "prompt": "a lighthouse at dusk", "negative": "text",
           "width": 512, "height": 256, "steps": 4, "cfg_scale": 1.0, "sampler": "euler",
           "seed": 42})
}

/// A stand-in for sd-server's `/sdapi/v1/txt2img`: answers `reply` after `delay`, and
/// keeps the requests it got.
async fn stand_in(reply: Value, delay: Duration) -> (String, Arc<Mutex<Vec<Value>>>) {
    let seen: Arc<Mutex<Vec<Value>>> = Arc::default();
    let kept = seen.clone();
    let app = axum::Router::new().route(
        "/sdapi/v1/txt2img",
        axum::routing::post(move |axum::Json(body): axum::Json<Value>| {
            kept.lock().unwrap().push(body);
            let reply = reply.clone();
            async move {
                tokio::time::sleep(delay).await;
                axum::Json(reply)
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), seen)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_picture_is_asked_for_as_the_unit_says_and_returned_as_png() {
    let (base, seen) = stand_in(
        json!({"images": ["iVBORw0KGgo="], "parameters": {}, "info": ""}),
        Duration::ZERO,
    )
    .await;
    let painter = Painter::at(test_model(), base);
    let out = tokio::task::spawn_blocking(move || painter.paint(&unit("test-sketch"), &|| false))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(out, json!({"png": "iVBORw0KGgo="}));
    let asked = seen.lock().unwrap()[0].clone();
    assert_eq!(
        asked,
        json!({"prompt": "a lighthouse at dusk", "negative_prompt": "text", "width": 512,
               "height": 256, "steps": 4, "cfg_scale": 1.0, "seed": 42, "batch_size": 1,
               "sampler_name": "euler"})
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn another_model_no_picture_and_a_called_off_unit_are_failures() {
    let (base, seen) = stand_in(json!({"images": []}), Duration::ZERO).await;
    let painter = Arc::new(Painter::at(test_model(), base));
    let p = painter.clone();
    let e = tokio::task::spawn_blocking(move || p.paint(&unit("another"), &|| false))
        .await
        .unwrap()
        .unwrap_err();
    assert!(format!("{e:#}").contains("not another"), "{e:#}");
    assert!(
        seen.lock().unwrap().is_empty(),
        "asked for another model's picture"
    );
    let p = painter.clone();
    let e = tokio::task::spawn_blocking(move || p.paint(&unit("test-sketch"), &|| false))
        .await
        .unwrap()
        .unwrap_err();
    assert!(format!("{e:#}").contains("no picture"), "{e:#}");

    // A picture that takes long, called off after a moment (spec 0029).
    let (base, _) = stand_in(json!({"images": ["x"]}), Duration::from_secs(30)).await;
    let painter = Painter::at(test_model(), base);
    let started = Instant::now();
    let e = tokio::task::spawn_blocking(move || {
        painter.paint(&unit("test-sketch"), &move || {
            started.elapsed() > Duration::from_millis(300)
        })
    })
    .await
    .unwrap()
    .unwrap_err();
    assert!(format!("{e:#}").contains("stopped"), "{e:#}");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn model_files_are_checked_and_unknown_roles_refused() {
    let dir = std::env::temp_dir().join(format!("painter-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let e = painter::verify(&dir, &dir).unwrap_err();
    assert!(format!("{e:#}").contains("holds no image model"), "{e:#}");

    let file = dir.join("model.gguf");
    std::fs::write(&file, b"weights").unwrap();
    let sha = "a5e6a4ec2b6b4bb83dbc8e4db40b9b1aec1c8b5a33ce7cf72e0bd5da5ac41a3b";
    let right = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(b"weights"));
    assert!(agent::model::check_file(&dir, &file, 7, &right).is_ok());
    // Remembered by size and time: still right, still checked against the catalog.
    assert!(agent::model::check_file(&dir, &file, 7, &right).is_ok());
    assert!(agent::model::check_file(&dir, &file, 7, sha).is_err());
    assert!(agent::model::check_file(&dir, &file, 8, &right).is_err());

    let bad = Painter::new(
        test_model(),
        "sd-server".into(),
        vec![("unet".into(), file)],
        dir.join("log"),
    );
    assert!(bad.is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

/// The real pinned sd-server, where `SWARM_REAL_LLAMA` is set (CI on Linux and Windows):
/// fetched from its release, checked, unpacked, and it runs. None on a computer without
/// a pinned build.
#[tokio::test]
async fn the_real_pinned_sd_server_runs_here() {
    if std::env::var_os("SWARM_REAL_LLAMA").is_none() {
        return;
    }
    let state = std::env::temp_dir().join(format!("sd-real-{}", uuid::Uuid::new_v4()));
    let program = painter::prepare_runtime(&state, "ws://127.0.0.1:9/ws/worker", None)
        .await
        .unwrap();
    let Some(program) = program else {
        let build = &img::catalog().sd_server;
        assert!(
            build
                .for_platform(std::env::consts::OS, std::env::consts::ARCH)
                .is_none()
        );
        return;
    };
    let out = std::process::Command::new(&program)
        .arg("--help")
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("--listen-port"), "{text}");
    assert!(text.contains("--diffusion-model"), "{text}");
    println!("{}: runs", program.display());
    std::fs::remove_dir_all(state).unwrap();
}

/// An sd-server that neither loads nor ends: a unit called off does not wait for it, and
/// neither does an agent that leaves.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_load_ends_with_its_unit_or_the_agent() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("swarm-sd-hang-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let program = dir.join("sd-server");
    std::fs::write(&program, "#!/bin/sh\nexec sleep 60\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let model = &protocol::templates::img::catalog().models[0];
    let painter = std::sync::Arc::new(
        agent::painter::Painter::new(model, program, Vec::new(), dir.join("log")).unwrap(),
    );

    let started = std::time::Instant::now();
    let error = tokio::task::spawn_blocking({
        let p = painter.clone();
        move || p.start(&|| started.elapsed() > std::time::Duration::from_millis(300))
    })
    .await
    .unwrap()
    .unwrap_err();
    assert!(error.to_string().contains("stopped before"), "{error:#}");

    let loading = tokio::task::spawn_blocking({
        let p = painter.clone();
        move || p.start(&|| false)
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    tokio::task::spawn_blocking(move || painter.shutdown())
        .await
        .unwrap();
    assert!(loading.await.unwrap().is_err());
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    let _ = std::fs::remove_dir_all(dir);
}
