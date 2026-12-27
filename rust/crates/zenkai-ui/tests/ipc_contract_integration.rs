use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use zenkai_ui::app::{AppConfig, AppCore};
use zenkai_ui::bridge::commands::{AuthLevel, IpcCommand};
use zenkai_ui::bridge::validation::sanitize_debug_log_msg;
use zenkai_ui::bridge::{
    dispatch_bridge, dispatch_bridge_with_origin, BridgeErrorCode, BridgeEvent, BridgeRequest,
    BridgeState,
};
use zenkai_ui::runtime::{run_with_cancel_and_timeout, CancelOrTimeout, TaskSupervisor};

#[tokio::test]
async fn app_core_initializes_once_and_shuts_down_gracefully() {
    let dir = std::env::temp_dir().join(format!("zenkai_appcore_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let cfg = AppConfig {
        data_dir: dir.clone(),
        shutdown_timeout: Duration::from_millis(500),
        ..Default::default()
    };
    let core = AppCore::new(cfg).unwrap();
    assert!(core.mark_initialized());
    assert!(!core.mark_initialized(), "double init must be prevented");
    assert!(core.is_initialized());

    // Track a background task that exits on shutdown signal.
    let mut rx = core.supervisor.subscribe_shutdown();
    core.supervisor.spawn_tracked(async move {
        let _ = rx.changed().await;
    });
    assert_eq!(core.supervisor.active_count(), 1);

    core.shutdown().await;
    assert!(core.is_shutting_down());
    assert_eq!(core.supervisor.active_count(), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn ipc_contract_enforces_origin_authorization_and_structured_errors() {
    let state = BridgeState::new_with_data_dir(Some(
        std::env::temp_dir().join(format!("zenkai_ipc_auth_{}", std::process::id())),
    ))
    .unwrap();

    // Untrusted origin denied even for Public commands.
    let denied = dispatch_bridge_with_origin(
        Arc::clone(&state),
        BridgeRequest {
            id: 1,
            method: "app:version".into(),
            params: Value::Null,
            correlation_id: Some("corr-1".into()),
        },
        false,
    )
    .await;
    assert!(!denied.ok);
    assert_eq!(denied.error_code, Some(BridgeErrorCode::Unauthorized));
    assert_eq!(denied.correlation_id.as_deref(), Some("corr-1"));

    // Unknown method returns UNKNOWN_METHOD.
    let unknown = dispatch_bridge(
        Arc::clone(&state),
        BridgeRequest {
            id: 2,
            method: "shell:exec".into(),
            params: json!({ "cmd": "whoami" }),
            correlation_id: Some("corr-2".into()),
        },
    )
    .await;
    assert!(!unknown.ok);
    assert_eq!(unknown.error_code, Some(BridgeErrorCode::UnknownMethod));

    // Invalid parameter shape rejected.
    let bad_shape = dispatch_bridge(
        Arc::clone(&state),
        BridgeRequest {
            id: 3,
            method: "settings:set".into(),
            params: json!([1, 2, 3]),
            correlation_id: None,
        },
    )
    .await;
    assert!(!bad_shape.ok);
    assert_eq!(bad_shape.error_code, Some(BridgeErrorCode::InvalidParams));

    // updater:* alias parity matches app:updateDiagnostics.
    let diag = dispatch_bridge(
        Arc::clone(&state),
        BridgeRequest {
            id: 4,
            method: "updater:diagnostics".into(),
            params: Value::Null,
            correlation_id: Some("corr-diag".into()),
        },
    )
    .await;
    assert!(diag.ok);
    assert_eq!(diag.correlation_id.as_deref(), Some("corr-diag"));
    assert!(diag.result.unwrap().get("currentVersion").is_some());

    // system:openExternal rejects zenkai:// and shell metacharacters.
    for bad_uri in [
        "zenkai://auth?token=secret",
        "http://example.com/",
        "https://example.com/?a=1&calc",
        "https://127.0.0.1/admin",
        "file:///etc/passwd",
    ] {
        let resp = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 10,
                method: "system:openExternal".into(),
                params: json!({ "url": bad_uri }),
                correlation_id: None,
            },
        )
        .await;
        assert!(!resp.ok, "expected rejection for {bad_uri}");
        assert_eq!(resp.error_code, Some(BridgeErrorCode::SecurityViolation));
    }

    // api:fetch rejects encoded traversal, backslashes, control chars, and disallowed methods.
    for bad_path in [
        "/api/../etc/passwd",
        "/api/%2e%2e/secret",
        "/api/movies\\..\\secret",
        "/api/user@evil.com",
        "/api/test?a=1%0d%0aX-Injected:1",
    ] {
        let resp = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 11,
                method: "api:fetch".into(),
                params: json!({ "path": bad_path }),
                correlation_id: None,
            },
        )
        .await;
        assert!(!resp.ok, "expected api:fetch rejection for {bad_path}");
        assert_eq!(resp.error_code, Some(BridgeErrorCode::SecurityViolation));
    }

    let bad_method = dispatch_bridge(
        Arc::clone(&state),
        BridgeRequest {
            id: 12,
            method: "api:fetch".into(),
            params: json!({ "path": "/api/movies/home", "method": "TRACE" }),
            correlation_id: None,
        },
    )
    .await;
    assert!(!bad_method.ok);
    assert_eq!(
        bad_method.error_code,
        Some(BridgeErrorCode::SecurityViolation)
    );

    // Secret-bearing debug logs are redacted cleanly.
    let redacted = sanitize_debug_log_msg("Authorization: Bearer topsecret123&api_key=abc456");
    assert!(!redacted.contains("topsecret123"));
    assert!(!redacted.contains("abc456"));

    // Command authorization tiers verify privileged separation.
    assert_eq!(
        IpcCommand::from_method("updater:install")
            .unwrap()
            .auth_level(),
        AuthLevel::Privileged
    );
    assert_eq!(
        IpcCommand::from_method("tmdb:setCredentials")
            .unwrap()
            .auth_level(),
        AuthLevel::Privileged
    );
    assert_eq!(
        IpcCommand::from_method("app:openFile")
            .unwrap()
            .auth_level(),
        AuthLevel::Sensitive
    );
    assert_eq!(
        IpcCommand::from_method("app:version").unwrap().auth_level(),
        AuthLevel::Public
    );

    let _ = std::fs::remove_dir_all(&state.data_dir);
}

#[tokio::test]
async fn task_supervisor_cancels_inflight_requests_and_times_out() {
    let sup = TaskSupervisor::new();
    let rx = sup.register_request(77);
    assert_eq!(sup.inflight_count(), 1);
    assert!(sup.cancel_request(77));
    assert_eq!(sup.inflight_count(), 0);
    let res = run_with_cancel_and_timeout(
        tokio::time::sleep(Duration::from_secs(5)),
        rx,
        Duration::from_secs(5),
    )
    .await;
    assert_eq!(res, Err(CancelOrTimeout::Cancelled));

    let rx2 = sup.register_request(88);
    let res2 = run_with_cancel_and_timeout(
        tokio::time::sleep(Duration::from_secs(5)),
        rx2,
        Duration::from_millis(20),
    )
    .await;
    assert_eq!(res2, Err(CancelOrTimeout::Timeout));
    sup.finish_request(88);
    assert_eq!(sup.inflight_count(), 0);
}

#[tokio::test]
async fn task_supervisor_prevents_request_id_collision_across_reload() {
    let sup = TaskSupervisor::new();
    // Simulate request id=1 from before WebView reload and request id=1 after reload.
    let (h_old, rx_old) = sup.register_request_handle(1);
    let (h_new, rx_new) = sup.register_request_handle(1);
    assert_ne!(h_old, h_new);
    assert_eq!(sup.inflight_count(), 2);

    // Completing the old handle must NOT delete the newer request's cancellation handle.
    sup.finish_request_handle(h_old);
    assert_eq!(sup.inflight_count(), 1);
    assert!(!*rx_old.borrow());
    assert!(!*rx_new.borrow());

    // Cancelling wire id=1 must target the remaining active (newer) handle.
    assert!(sup.cancel_request(1));
    assert!(*rx_new.borrow());
    assert_eq!(sup.inflight_count(), 0);

    // When both overlap, cancel_request(1) targets the most recent (higher handle_id).
    let (h_a, rx_a) = sup.register_request_handle(1);
    let (h_b, rx_b) = sup.register_request_handle(1);
    assert!(h_b > h_a);
    assert!(sup.cancel_request(1));
    assert!(!*rx_a.borrow());
    assert!(*rx_b.borrow());
    sup.finish_request_handle(h_a);
    assert_eq!(sup.inflight_count(), 0);
}

#[tokio::test]
async fn task_supervisor_aborts_stragglers_and_is_panic_safe() {
    let sup = TaskSupervisor::new();
    // Panicking task must still decrement active_count via Drop guard.
    sup.spawn_tracked(async move {
        panic!("intentional task panic");
    });
    // Task ignoring cancellation must be aborted & reaped on shutdown timeout.
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag_clone = std::sync::Arc::clone(&flag);
    sup.spawn_tracked(async move {
        tokio::time::sleep(Duration::from_secs(60)).await;
        flag_clone.store(true, std::sync::atomic::Ordering::Release);
    });
    sup.shutdown(Duration::from_millis(30)).await;
    assert_eq!(sup.active_count(), 0);
    assert!(!flag.load(std::sync::atomic::Ordering::Acquire));
}

#[tokio::test]
async fn startup_recovers_interrupted_downloads_and_emits_typed_events() {
    let dir = std::env::temp_dir().join(format!("zenkai_dl_recover_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("zenkai.db");

    // Seed an active download simulating an abrupt crash.
    {
        let st = zenkai_core::Storage::open_file(&db_path).unwrap();
        st.upsert_download(&zenkai_core::DownloadRecord {
            id: "interrupted-1".into(),
            name: "Show Ep 1".into(),
            status: "active".into(),
            bytes: 4096,
            total: 10000,
            source_url: None,
            anilist_id: Some(21),
            episode: Some(1),
            audio: Some("sub".into()),
            server: Some("megaplay".into()),
            segments_total: 10,
            segments_done: 4,
            output_path: None,
            error: None,
        })
        .unwrap();
    }

    let state = BridgeState::new_with_data_dir(Some(dir.clone())).unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    state.set_event_sender(tx);

    let list_resp = dispatch_bridge(
        Arc::clone(&state),
        BridgeRequest {
            id: 1,
            method: "downloads:list".into(),
            params: Value::Null,
            correlation_id: None,
        },
    )
    .await;
    assert!(list_resp.ok);
    let items = list_resp.result.unwrap();
    assert_eq!(items[0]["id"], "interrupted-1");
    assert_eq!(
        items[0]["status"], "paused",
        "stale active download must recover to paused on startup"
    );

    // Pausing emits typed downloads:progress event.
    let pause_resp = dispatch_bridge(
        Arc::clone(&state),
        BridgeRequest {
            id: 2,
            method: "downloads:pause".into(),
            params: json!({ "id": "interrupted-1" }),
            correlation_id: None,
        },
    )
    .await;
    assert!(pause_resp.ok);
    let (ev_name, ev_payload) = rx.try_recv().expect("expected downloads:progress event");
    assert_eq!(
        ev_name,
        BridgeEvent::DownloadsProgress {
            id: String::new(),
            status: String::new(),
            bytes: 0,
            total: 0,
            segments_done: 0,
            segments_total: 0,
            error: None,
        }
        .name()
    );
    assert_eq!(ev_payload["id"], "interrupted-1");
    assert_eq!(ev_payload["status"], "paused");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn origin_check_aliases_gpu_policy_and_init_script_integration() {
    use zenkai_ui::webview::{build_init_script, is_trusted_ipc_origin};

    // IPC sender origin check must reject about:blank, external origins, and internal proxy paths.
    assert!(is_trusted_ipc_origin("zenkai-app://localhost/"));
    assert!(is_trusted_ipc_origin("zenkai-app://localhost/downloads"));
    assert!(!is_trusted_ipc_origin("about:blank"));
    assert!(!is_trusted_ipc_origin("https://evil.example/"));
    assert!(!is_trusted_ipc_origin(
        "zenkai-app://localhost/__proxy?url=https://x"
    ));
    assert!(!is_trusted_ipc_origin(
        "zenkai-app://localhost/__player-frame?width=10"
    ));

    // All legacy/alias command pairs must resolve to the exact same command & auth tier.
    for (a, b) in [
        ("app:checkUpdate", "updater:check"),
        ("app:startUpdateDownload", "updater:start-download"),
        ("app:installUpdate", "updater:install"),
        ("app:updateDiagnostics", "updater:diagnostics"),
    ] {
        let ca = IpcCommand::from_method(a).unwrap();
        let cb = IpcCommand::from_method(b).unwrap();
        assert_eq!(ca, cb);
        assert_eq!(ca.auth_level(), cb.auth_level());
    }

    // Init script must expose live downloads.onProgress, loadWebPortal, and ipc.cancel.
    let script = build_init_script(true);
    assert!(script.contains("onProgress: (cb) => on(\"downloads:progress\", cb)"));
    assert!(script.contains("loadWebPortal: () => invoke(\"window:loadWebPortal\")"));
    assert!(script.contains("cancel: (id) => invoke(\"ipc:cancel\", { id })"));

    // gpu:getDiagnostics returns real enhancementPolicy evaluated by zenkai-gpu::policy.
    let state = BridgeState::new_with_data_dir(Some(
        std::env::temp_dir().join(format!("zenkai_gpu_pol_{}", std::process::id())),
    ))
    .unwrap();
    let resp = dispatch_bridge(
        Arc::clone(&state),
        BridgeRequest {
            id: 20,
            method: "gpu:getDiagnostics".into(),
            params: Value::Null,
            correlation_id: None,
        },
    )
    .await;
    assert!(resp.ok);
    let body = resp.result.unwrap();
    assert!(
        body.get("enhancementPolicy").is_some(),
        "gpu:getDiagnostics must report real enhancementPolicy"
    );
    assert!(
        body.get("pipelineMetrics").is_some(),
        "gpu:getDiagnostics must report real pipelineMetrics"
    );
    assert!(
        body.get("nativePlatformCapabilities").is_some(),
        "gpu:getDiagnostics must report nativePlatformCapabilities"
    );
    assert_eq!(
        body["nativePlatformCapabilities"]["notifications_implemented"], false,
        "headless default NoopNotificationSink must never report active notifications"
    );
    assert_eq!(body["notificationStatus"]["backend"], "noop");
    assert_eq!(body["notificationStatus"]["supported"], false);
    assert_eq!(body["pipelineMetrics"]["presented_confirmed"], false);
    assert_eq!(body["pipelineMetrics"]["hardware_verified"], false);

    // Non-GET api:fetch must be rejected rather than silently downgraded to GET.
    let post_resp = dispatch_bridge(
        Arc::clone(&state),
        BridgeRequest {
            id: 21,
            method: "api:fetch".into(),
            params: json!({ "path": "/api/movies/home", "method": "POST" }),
            correlation_id: None,
        },
    )
    .await;
    assert!(!post_resp.ok);
    assert_eq!(
        post_resp.error_code,
        Some(BridgeErrorCode::SecurityViolation)
    );

    let _ = std::fs::remove_dir_all(&state.data_dir);
}

#[tokio::test]
async fn aggregate_playback_state_protects_updater_install() {
    let dir = std::env::temp_dir().join(format!("zenkai_m79d_pb_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let core = AppCore::new(AppConfig {
        data_dir: dir.clone(),
        ..Default::default()
    })
    .expect("isolated AppCore");
    let state = core.bridge.clone();

    // Initially idle.
    assert!(!state.is_any_playback_active());
    assert!(!*state.is_playing.lock().unwrap());

    // HTML5 playback alone activates aggregate and blocks updater install.
    let html5_on = dispatch_bridge(
        Arc::clone(&state),
        BridgeRequest {
            id: 30,
            method: "playback:state".into(),
            params: json!({ "isPlaying": true }),
            correlation_id: Some("pb-1".into()),
        },
    )
    .await;
    assert!(html5_on.ok);
    assert_eq!(html5_on.correlation_id.as_deref(), Some("pb-1"));
    assert!(state.is_any_playback_active());
    assert!(*state.is_playing.lock().unwrap());

    let blocked_html5 = dispatch_bridge(
        Arc::clone(&state),
        BridgeRequest {
            id: 31,
            method: "updater:install".into(),
            params: json!({}),
            correlation_id: Some("upd-1".into()),
        },
    )
    .await;
    assert!(!blocked_html5.ok);
    assert!(blocked_html5
        .error
        .as_deref()
        .unwrap_or("")
        .to_lowercase()
        .contains("playback"));

    // Both native mpv and HTML5 playing: closing/pausing mpv must NOT clear HTML5 state.
    state.set_mpv_playing(true);
    let close_resp = dispatch_bridge(
        Arc::clone(&state),
        BridgeRequest {
            id: 32,
            method: "player:close".into(),
            params: json!(null),
            correlation_id: None,
        },
    )
    .await;
    assert!(close_resp.ok);
    assert!(state.is_any_playback_active());
    assert!(*state.is_playing.lock().unwrap());

    // Clearing HTML5 state now makes aggregate idle.
    let html5_off = dispatch_bridge(
        Arc::clone(&state),
        BridgeRequest {
            id: 33,
            method: "playback:state".into(),
            params: json!({ "isPlaying": false }),
            correlation_id: None,
        },
    )
    .await;
    assert!(html5_off.ok);
    assert!(!state.is_any_playback_active());
    assert!(!*state.is_playing.lock().unwrap());

    // Invalid payload rejected cleanly with INVALID_PARAMS.
    let bad = dispatch_bridge(
        Arc::clone(&state),
        BridgeRequest {
            id: 34,
            method: "playback:state".into(),
            params: json!({ "isPlaying": "yes" }),
            correlation_id: None,
        },
    )
    .await;
    assert!(!bad.ok);
    assert_eq!(bad.error_code, Some(BridgeErrorCode::InvalidParams));

    // Shutdown clears any lingering active playback from either source.
    state.set_mpv_playing(true);
    state.set_html5_playing(true);
    state.begin_shutdown();
    assert!(!state.is_any_playback_active());
    assert!(!*state.is_playing.lock().unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_mpv_and_html5_transitions_never_leave_stale_aggregate() {
    use std::sync::atomic::Ordering;
    use std::sync::Barrier;

    let dir = std::env::temp_dir().join(format!("zenkai_m79e_race_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let core = AppCore::new(AppConfig {
        data_dir: dir.clone(),
        ..Default::default()
    })
    .expect("isolated AppCore");
    let state = core.bridge.clone();

    let rounds = 500usize;
    let barrier = Arc::new(Barrier::new(3));

    let s_mpv = Arc::clone(&state);
    let b_mpv = Arc::clone(&barrier);
    let t_mpv = std::thread::spawn(move || {
        for i in 0..rounds {
            s_mpv.set_mpv_playing(true);
            s_mpv.set_html5_playing(false);
            b_mpv.wait();
            s_mpv.set_mpv_playing(i % 2 == 1);
            b_mpv.wait();
            b_mpv.wait();
        }
    });

    let s_html = Arc::clone(&state);
    let b_html = Arc::clone(&barrier);
    let t_html = std::thread::spawn(move || {
        for i in 0..rounds {
            b_html.wait();
            s_html.set_html5_playing(i % 2 == 0);
            b_html.wait();
            b_html.wait();
        }
    });

    for _ in 0..rounds {
        barrier.wait();
        barrier.wait();
        let agg_locked = *state.is_playing.lock().unwrap();
        let expected = state.mpv_playing.load(Ordering::Acquire)
            || state.html5_playing.load(Ordering::Acquire);
        assert_eq!(
            agg_locked, expected,
            "aggregate is_playing diverged from mpv_playing || html5_playing"
        );
        assert_eq!(state.is_any_playback_active(), expected);
        barrier.wait();
    }

    t_mpv.join().unwrap();
    t_html.join().unwrap();

    // Shutdown always clears both sources and the aggregate.
    state.begin_shutdown();
    assert!(!state.mpv_playing.load(Ordering::Acquire));
    assert!(!state.html5_playing.load(Ordering::Acquire));
    assert!(!state.is_any_playback_active());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn task_supervisor_rejects_spawns_during_and_after_shutdown() {
    use std::sync::atomic::Ordering;

    let sup = Arc::new(TaskSupervisor::new());
    let executed_after_shutdown = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let shutdown_done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let accepted = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let rejected = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    let handle = tokio::runtime::Handle::current();
    let barrier = Arc::new(std::sync::Barrier::new(9));
    let mut spawners = Vec::new();
    for _ in 0..8 {
        let sup_c = Arc::clone(&sup);
        let h_c = handle.clone();
        let b = Arc::clone(&barrier);
        let acc = Arc::clone(&accepted);
        let rej = Arc::clone(&rejected);
        let done_c = Arc::clone(&shutdown_done);
        let bad_c = Arc::clone(&executed_after_shutdown);
        spawners.push(std::thread::spawn(move || {
            let _enter = h_c.enter();
            b.wait();
            for _ in 0..40 {
                let done_inner = Arc::clone(&done_c);
                let bad_inner = Arc::clone(&bad_c);
                let ok = sup_c.spawn_tracked(async move {
                    if done_inner.load(Ordering::Acquire) {
                        bad_inner.store(true, Ordering::Release);
                    }
                    tokio::time::sleep(Duration::from_millis(2)).await;
                });
                if ok {
                    acc.fetch_add(1, Ordering::Relaxed);
                } else {
                    rej.fetch_add(1, Ordering::Relaxed);
                }
            }
        }));
    }

    barrier.wait();
    sup.shutdown(Duration::from_millis(200)).await;
    shutdown_done.store(true, Ordering::Release);

    for t in spawners {
        t.join().unwrap();
    }

    // Any spawn attempted after shutdown completes MUST be rejected.
    let late_ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let late_ran_c = Arc::clone(&late_ran);
    assert!(!sup.spawn_tracked(async move {
        late_ran_c.store(true, Ordering::Release);
    }));
    tokio::time::sleep(Duration::from_millis(10)).await;

    assert!(sup.is_shutting_down());
    assert_eq!(sup.active_count(), 0);
    assert!(!late_ran.load(Ordering::Acquire));
    assert!(!executed_after_shutdown.load(Ordering::Acquire));
    assert!(rejected.load(Ordering::Relaxed) > 0);
}
