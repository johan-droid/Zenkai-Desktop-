use super::*;
use crate::bridge::commands::api_router::{
    movie_details_to_tmdb_json, movie_episodes_to_tmdb_json, movie_item_to_tmdb_json,
};
use std::path::Path;
#[cfg(any(feature = "test-fault-injection", feature = "test-local-fixtures"))]
use std::sync::Mutex;
use zenkai_api::{MovieDetails, MovieEpisode, MovieItem};

#[cfg(any(feature = "test-fault-injection", feature = "test-local-fixtures"))]
static TEST_HOOK_LOCK: Mutex<()> = Mutex::new(());

/// The binary `/__player-frame` endpoint and the JSON `player:renderFrame`
/// method share `render_player_frame`; without an active MpvEngine it must
/// fail closed with a self-describing error (the protocol handler maps it
/// to HTTP 503 and the renderer back-retries while buffering).
#[test]
fn render_player_frame_fails_closed_without_an_active_player() {
    let state = BridgeState::new_in_memory().unwrap();
    let err = state
        .render_player_frame(320, 180)
        .expect_err("render must fail without an active mpv player");
    assert!(
        err.to_string().contains("player not loaded"),
        "unexpected error: {err}"
    );
}

#[test]
fn bridge_settings_tmdb_and_security_work_without_exposing_secrets() {
    #[cfg(any(feature = "test-fault-injection", feature = "test-local-fixtures"))]
    let _hook_guard = TEST_HOOK_LOCK.lock().unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let state = BridgeState::new_in_memory().unwrap();

    rt.block_on(async {
        let ver = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 1,
                method: "app:version".into(),
                params: Value::Null,
                correlation_id: None,
            },
        )
        .await;
        assert!(ver.ok);

        let set_tmdb = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 2,
                method: "tmdb:setCredentials".into(),
                params: json!({ "credential": "test_secret_tmdb_key" }),
                correlation_id: None,
            },
        )
        .await;
        assert!(set_tmdb.ok);
        let s_txt = serde_json::to_string(&set_tmdb).unwrap();
        assert!(!s_txt.contains("test_secret_tmdb_key"));
        assert_eq!(set_tmdb.result.unwrap()["configured"], json!(true));

        let clear_tmdb = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 3,
                method: "tmdb:clearCredentials".into(),
                params: Value::Null,
                correlation_id: None,
            },
        )
        .await;
        assert!(clear_tmdb.ok);

        let bad_ext = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 4,
                method: "system:openExternal".into(),
                params: json!("javascript:alert(1)"),
                correlation_id: None,
            },
        )
        .await;
        assert!(!bad_ext.ok);

        let bad_file = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 5,
                method: "app:openFile".into(),
                params: json!("/etc/passwd"),
                correlation_id: None,
            },
        )
        .await;
        assert!(!bad_file.ok);

        let srv = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 6,
                method: "api:fetch".into(),
                params: json!({ "path": "/api/servers-available?id=21&ep=1&title=One+Piece" }),
                correlation_id: None,
            },
        )
        .await;
        assert!(srv.ok, "servers-available failed: {:?}", srv.error);
        let srv_res = srv.result.unwrap();
        assert_eq!(srv_res["success"], json!(true));
        assert!(srv_res["servers"]["megaplay"]["sub"].as_bool() == Some(true));

        let novel = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 7,
                method: "api:fetch".into(),
                params: json!({ "path": "/api/novel/home?source=novelfire" }),
                correlation_id: None,
            },
        )
        .await;
        assert!(novel.ok, "novel home failed: {:?}", novel.error);

        // Path traversal / unsafe api:fetch rejection
        let bad_api = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 8,
                method: "api:fetch".into(),
                params: json!({ "path": "/api/../etc/passwd" }),
                correlation_id: None,
            },
        )
        .await;
        assert!(!bad_api.ok);

        // Playback state & upscale & close lifecycle
        let pb = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 9,
                method: "player:play".into(),
                params: json!({}),
                correlation_id: None,
            },
        )
        .await;
        assert!(pb.ok);
        assert!(*state.is_playing.lock().unwrap());

        let up = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 10,
                method: "player:setUpscale".into(),
                params: json!({ "enabled": true }),
                correlation_id: None,
            },
        )
        .await;
        assert!(up.ok);
        assert_eq!(up.result.unwrap()["aiUpscale"], json!(true));

        let cl = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 11,
                method: "player:close".into(),
                params: Value::Null,
                correlation_id: None,
            },
        )
        .await;
        assert!(cl.ok);
        assert!(!*state.is_playing.lock().unwrap());

        // Downloads: duplicate prevention, storage freeBytes > 0, pause, remove
        let dl1 = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 12,
                method: "downloads:start".into(),
                params: json!({ "id": "dl_test_1", "name": "Test Ep", "anilistId": 0 }),
                correlation_id: None,
            },
        )
        .await;
        assert!(dl1.ok);
        let dl_dup = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 13,
                method: "downloads:start".into(),
                params: json!({ "id": "dl_test_1", "name": "Test Ep", "anilistId": 0 }),
                correlation_id: None,
            },
        )
        .await;
        assert!(!dl_dup.ok, "duplicate active download must be rejected");

        let stg = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 14,
                method: "downloads:storage".into(),
                params: Value::Null,
                correlation_id: None,
            },
        )
        .await;
        assert!(stg.ok);
        assert!(stg.result.unwrap()["freeBytes"].as_u64().unwrap_or(0) > 0);

        let pause_dl = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 15,
                method: "downloads:pause".into(),
                params: json!({ "id": "dl_test_1" }),
                correlation_id: None,
            },
        )
        .await;
        assert!(pause_dl.ok);

        let rm_dl = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 16,
                method: "downloads:remove".into(),
                params: json!({ "id": "dl_test_1" }),
                correlation_id: None,
            },
        )
        .await;
        assert!(rm_dl.ok);

        // Real libmpv + LiveGpuUpscaler + preservePosition + repeated open/close cycle
        let dir = std::env::temp_dir().join(format!("zenkai_bridge_mpv_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mp4_1 = dir.join("ep1.mp4");
        let mp4_2 = dir.join("ep2.mp4");
        let ff = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x180:rate=24",
                "-t",
                "3",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                mp4_1.to_str().unwrap(),
            ])
            .output();
        if let Ok(out) = ff {
            if out.status.success() {
                std::fs::copy(&mp4_1, &mp4_2).unwrap();

                let l1 = dispatch_bridge(
                    Arc::clone(&state),
                    BridgeRequest {
                        id: 20,
                        method: "player:load".into(),
                        params: json!({ "url": mp4_1.to_str().unwrap() }),
                        correlation_id: None,
                    },
                )
                .await;
                assert!(l1.ok);

                for _ in 0..30 {
                    if let Some(s) = state.snapshot_player_state() {
                        if s["loaded"].as_bool() == Some(true) {
                            break;
                        }
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                let _ = dispatch_bridge(
                    Arc::clone(&state),
                    BridgeRequest {
                        id: 21,
                        method: "player:seek".into(),
                        params: json!({ "position": 1.5 }),
                        correlation_id: None,
                    },
                )
                .await;
                let _ = state.snapshot_player_state();

                let rf = dispatch_bridge(
                    Arc::clone(&state),
                    BridgeRequest {
                        id: 22,
                        method: "player:renderFrame".into(),
                        params: json!({ "width": 320, "height": 180 }),
                        correlation_id: None,
                    },
                )
                .await;
                assert!(rf.ok, "renderFrame failed: {:?}", rf.error);
                let rf_val = rf.result.unwrap();
                assert_eq!(rf_val["upscaled"], json!(true));
                assert_eq!(rf_val["width"], json!(640));
                assert_eq!(rf_val["height"], json!(360));

                // Stream switch with preservePosition: true
                let l2 = dispatch_bridge(
                    Arc::clone(&state),
                    BridgeRequest {
                        id: 23,
                        method: "player:load".into(),
                        params: json!({ "url": mp4_2.to_str().unwrap(), "preservePosition": true }),
                        correlation_id: None,
                    },
                )
                .await;
                assert!(l2.ok);
                for _ in 0..30 {
                    if let Some(s) = state.snapshot_player_state() {
                        if s["loaded"].as_bool() == Some(true)
                            && s["position"].as_f64().unwrap_or(0.0) >= 1.0
                        {
                            break;
                        }
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                let final_s = state.snapshot_player_state().unwrap();
                assert!(
                    final_s["position"].as_f64().unwrap_or(0.0) >= 1.0,
                    "expected preserved position >= 1.0, got {:?}",
                    final_s
                );

                // Close and re-open cycle
                assert!(
                    dispatch_bridge(
                        Arc::clone(&state),
                        BridgeRequest {
                            id: 24,
                            method: "player:close".into(),
                            params: Value::Null,
                            correlation_id: None
                        },
                    )
                    .await
                    .ok
                );
                assert!(state.snapshot_player_state().is_none());
                assert!(
                    dispatch_bridge(
                        Arc::clone(&state),
                        BridgeRequest {
                            id: 25,
                            method: "player:load".into(),
                            params: json!({ "url": mp4_1.to_str().unwrap() }),
                            correlation_id: None
                        },
                    )
                    .await
                    .ok
                );
                assert!(
                    dispatch_bridge(
                        Arc::clone(&state),
                        BridgeRequest {
                            id: 26,
                            method: "player:close".into(),
                            params: Value::Null,
                            correlation_id: None
                        },
                    )
                    .await
                    .ok
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    });
}

#[test]
fn phase_d_downloads_path_settings_parity_and_updater_fail_closed() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let state = BridgeState::new_in_memory().unwrap();
    rt.block_on(async {
        // 1. Download path mapping
        {
            let st = state.storage.lock().unwrap();
            st.upsert_download(&DownloadRecord {
                id: "dl-path-1".into(),
                name: "Episode.mp4".into(),
                status: "done".into(),
                bytes: 100,
                total: 100,
                source_url: Some("https://secret.example/x.mp4".into()),
                anilist_id: Some(21),
                episode: Some(1),
                audio: Some("sub".into()),
                server: Some("megaplay".into()),
                segments_total: 1,
                segments_done: 1,
                output_path: Some("/tmp/Episode.mp4".into()),
                error: None,
            })
            .unwrap();
        }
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
        let arr = list_resp.result.unwrap();
        assert_eq!(arr[0]["path"], "/tmp/Episode.mp4");
        assert_eq!(arr[0]["outputPath"], "/tmp/Episode.mp4");
        assert!(arr[0].get("sourceUrl").is_none());

        // 2. Settings parity
        let s_init = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 2,
                method: "settings:get".into(),
                params: Value::Null,
                correlation_id: None,
            },
        )
        .await;
        assert!(s_init.ok);
        assert_eq!(s_init.result.as_ref().unwrap()["spoilerFree"], false);
        assert_eq!(s_init.result.as_ref().unwrap()["theme"], "dark");

        let s_upd = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 3,
                method: "settings:set".into(),
                params: json!({
                    "spoilerFree": true,
                    "theme": "light",
                    "pauseOnClose": false,
                    "rpcEnabled": false,
                    "subtitleDelay": -150
                }),
                correlation_id: None,
            },
        )
        .await;
        assert!(s_upd.ok);
        let res = s_upd.result.unwrap();
        assert_eq!(res["spoilerFree"], true);
        assert_eq!(res["theme"], "light");
        assert_eq!(res["pauseOnClose"], false);
        assert_eq!(res["rpcEnabled"], false);
        assert_eq!(res["subtitleDelay"], -150);

        let bad_theme = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 4,
                method: "settings:set".into(),
                params: json!({ "theme": "neon-invalid" }),
                correlation_id: None,
            },
        )
        .await;
        assert!(!bad_theme.ok);

        // 3. Updater fails closed without verified manifest & blocks SSRF manifest URLs
        let dl_fail = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 5,
                method: "app:startUpdateDownload".into(),
                params: Value::Null,
                correlation_id: None,
            },
        )
        .await;
        assert!(dl_fail.ok);
        assert_eq!(dl_fail.result.unwrap()["success"], false);

        let ssrf_dl = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 51,
                method: "app:startUpdateDownload".into(),
                params: json!({
                    "manifestUrl": "http://127.0.0.1:9/manifest.json",
                    "signatureUrl": "http://127.0.0.1:9/manifest.sig"
                }),
                correlation_id: None,
            },
        )
        .await;
        assert!(ssrf_dl.ok);
        assert_eq!(ssrf_dl.result.unwrap()["success"], false);

        let diag = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 52,
                method: "app:updateDiagnostics".into(),
                params: Value::Null,
                correlation_id: None,
            },
        )
        .await;
        assert!(diag.ok);
        let diag_res = diag.result.unwrap();
        assert_eq!(diag_res["currentVersion"], APP_VERSION);
        assert_eq!(diag_res["downloadState"], "failed");
        assert_eq!(diag_res["verificationState"], "failed");
        assert!(diag_res["selfUpdateSupported"].is_boolean());
        assert!(diag_res["installKind"].is_string());

        let inst_fail = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 6,
                method: "app:installUpdate".into(),
                params: Value::Null,
                correlation_id: None,
            },
        )
        .await;
        assert!(!inst_fail.ok);

        // 4. Active playback defers update install
        state.set_mpv_playing(true);
        let inst_play = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 7,
                method: "app:installUpdate".into(),
                params: Value::Null,
                correlation_id: None,
            },
        )
        .await;
        assert!(!inst_play.ok);
        state.set_mpv_playing(false);

        // 5. Poisoned lock returns controlled error instead of panicking
        let poisoned_state = BridgeState::new_in_memory().unwrap();
        let p_clone = Arc::clone(&poisoned_state);
        let _ = std::thread::spawn(move || {
            let _g = p_clone.storage.lock().unwrap();
            panic!("intentional poison");
        })
        .join();
        let poisoned_resp = dispatch_bridge(
            poisoned_state,
            BridgeRequest {
                id: 8,
                method: "settings:get".into(),
                params: Value::Null,
                correlation_id: None,
            },
        )
        .await;
        assert!(!poisoned_resp.ok);
        assert!(poisoned_resp.error.unwrap_or_default().contains("poisoned"));
    });
}

#[test]
fn parse_posix_df_avail_bytes_handles_linux_and_macos() {
    let linux = "Filesystem     1024-blocks     Used Available Capacity Mounted on\n/dev/nvme0n1p7   152674828 86845088  58001520      60% /\n";
    assert_eq!(parse_posix_df_avail_bytes(linux), 58001520 * 1024);

    let macos = "Filesystem 1024-blocks     Used Available Capacity Mounted on\n/dev/disk3s1  482797652 21000000 123456789    15% /System/Volumes/Data Space\n";
    assert_eq!(parse_posix_df_avail_bytes(macos), 123456789 * 1024);

    assert_eq!(parse_posix_df_avail_bytes(""), 0);
}

#[test]
fn player_volume_and_fullscreen_controls_round_trip() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let state = BridgeState::new_in_memory().unwrap();
    rt.block_on(async {
        let vol_res = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 1,
                method: "player:setVolume".into(),
                params: json!({ "volume": 65 }),
                correlation_id: None,
            },
        )
        .await;
        assert!(vol_res.ok);
        assert_eq!(vol_res.result.unwrap()["volume"], 65);

        let clamped_res = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 2,
                method: "player:setVolume".into(),
                params: json!({ "volume": 250 }),
                correlation_id: None,
            },
        )
        .await;
        assert!(clamped_res.ok);
        assert_eq!(clamped_res.result.unwrap()["volume"], 150);

        let fs_on = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 3,
                method: "player:setFullscreen".into(),
                params: json!({ "fullscreen": true }),
                correlation_id: None,
            },
        )
        .await;
        assert!(fs_on.ok);
        assert_eq!(fs_on.result.unwrap()["fullscreen"], true);

        let st = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 4,
                method: "player:state".into(),
                params: Value::Null,
                correlation_id: None,
            },
        )
        .await;
        assert!(st.ok);
        let st_val = st.result.unwrap();
        assert_eq!(st_val["fullscreen"], true);
        assert_eq!(st_val["volume"], 100);
        assert_eq!(st_val["muted"], false);

        let fs_off = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 5,
                method: "player:setFullscreen".into(),
                params: json!({ "fullscreen": false }),
                correlation_id: None,
            },
        )
        .await;
        assert!(fs_off.ok);
        assert_eq!(fs_off.result.unwrap()["fullscreen"], false);
    });
}

#[test]
fn stability_regression_playback_controls_and_updater_cycles() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let fixture = std::fs::canonicalize(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/e2e/fixtures/tiny.mp4"),
    )
    .expect("tracked tiny.mp4 fixture must exist");
    let dir = std::env::temp_dir().join(format!("zenkai_stab_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let data_dir = dir.join("data");
    let state = BridgeState::new_with_data_dir(Some(data_dir)).unwrap();

    rt.block_on(async {
        for cycle in 0..3 {
            let load = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 10 + cycle * 10,
                    method: "player:load".into(),
                    params: json!({ "url": fixture.to_str().unwrap() }),
                    correlation_id: None,
                },
            )
            .await;
            assert!(load.ok, "cycle {cycle} load failed: {:?}", load.error);
            for _ in 0..60 {
                if state
                    .snapshot_player_state()
                    .and_then(|s| s["loaded"].as_bool())
                    == Some(true)
                {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
            for (offset, method, params) in [
                (1, "player:play", Value::Null),
                (2, "player:seek", json!({ "position": 0.2 })),
                (3, "player:setVolume", json!({ "volume": 40 + cycle * 15 })),
                (4, "player:setMuted", json!({ "muted": cycle % 2 == 0 })),
                (
                    5,
                    "player:setFullscreen",
                    json!({ "fullscreen": cycle % 2 == 0 }),
                ),
                (6, "player:pause", Value::Null),
                (7, "player:close", Value::Null),
            ] {
                let resp = dispatch_bridge(
                    Arc::clone(&state),
                    BridgeRequest {
                        id: 10 + cycle * 10 + offset,
                        method: method.into(),
                        params,
                        correlation_id: None,
                    },
                )
                .await;
                assert!(resp.ok, "cycle {cycle} {method} failed: {:?}", resp.error);
            }

            let dl = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 18 + cycle * 10,
                    method: "app:startUpdateDownload".into(),
                    params: Value::Null,
                    correlation_id: None,
                },
            )
            .await;
            assert!(dl.ok);
            assert_eq!(dl.result.unwrap()["success"], false);
            let diag = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 19 + cycle * 10,
                    method: "app:updateDiagnostics".into(),
                    params: Value::Null,
                    correlation_id: None,
                },
            )
            .await;
            assert!(diag.ok);
            assert_eq!(diag.result.unwrap()["downloadState"], "failed");
        }
        let fs_reset = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 99,
                method: "player:setFullscreen".into(),
                params: json!({ "fullscreen": false }),
                correlation_id: None,
            },
        )
        .await;
        assert!(fs_reset.ok);
    });

    let ok_db = state.storage.lock().unwrap().quick_check().unwrap();
    assert!(ok_db, "SQLite quick_check failed after stability cycles");
    drop(state);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Test-only fault injection must prove GPU enhancement is optional: shader
/// init and render failures fall back to the normal frame, playback keeps
/// advancing, resources are released on disable, and re-enabling recovers.
#[cfg(all(test, feature = "test-fault-injection"))]
#[test]
fn gpu_faults_fall_back_to_normal_playback_and_recover() {
    #[cfg(any(feature = "test-fault-injection", feature = "test-local-fixtures"))]
    let _hook_guard = TEST_HOOK_LOCK.lock().unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let state = BridgeState::new_in_memory().unwrap();
    let dir = std::env::temp_dir().join(format!("zenkai_gpu_fault_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mp4 = dir.join("clip.mp4");
    let ff = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=320x180:rate=24",
            "-t",
            "3",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            mp4.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(ff.success(), "ffmpeg fixture generation failed");
    zenkai_gpu::test_hooks::set(false, false);

    rt.block_on(async {
        let load = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 1,
                method: "player:load".into(),
                params: json!({ "url": mp4.to_str().unwrap() }),
                correlation_id: None,
            },
        )
        .await;
        assert!(load.ok, "load failed: {:?}", load.error);
        for _ in 0..40 {
            if state
                .snapshot_player_state()
                .and_then(|s| s["loaded"].as_bool())
                == Some(true)
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(
            state.snapshot_player_state().unwrap()["loaded"],
            json!(true)
        );

        // 1. Shader initialization failure: no GPU resource acquired.
        zenkai_gpu::test_hooks::set(true, false);
        let on = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 2,
                method: "player:setUpscale".into(),
                params: json!({ "enabled": true }),
                correlation_id: None,
            },
        )
        .await;
        assert!(on.ok, "setUpscale failed: {:?}", on.error);
        assert_eq!(on.result.unwrap()["gpuInitialized"], json!(false));
        assert!(
            state.upscaler.lock().unwrap().is_none(),
            "failed init must not retain a device"
        );

        // 2. Normal frame path keeps working and playback advances.
        let rf = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 3,
                method: "player:renderFrame".into(),
                params: json!({ "width": 320, "height": 180 }),
                correlation_id: None,
            },
        )
        .await;
        assert!(
            rf.ok,
            "renderFrame panicked/errored on init failure: {:?}",
            rf.error
        );
        let rfv = rf.result.unwrap();
        assert_eq!(rfv["upscaled"], json!(false));
        assert_eq!(rfv["width"], json!(320));
        assert_eq!(rfv["height"], json!(180));
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        let pos = state.snapshot_player_state().unwrap()["position"]
            .as_f64()
            .unwrap_or(0.0);
        assert!(
            pos > 0.0,
            "playback stopped after GPU init failure, pos={pos}"
        );

        // 3. Shader execution failure after a successful init: still normal frame.
        zenkai_gpu::test_hooks::set(false, false);
        let ready = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 4,
                method: "player:setUpscale".into(),
                params: json!({ "enabled": true }),
                correlation_id: None,
            },
        )
        .await;
        assert_eq!(ready.result.unwrap()["gpuInitialized"], json!(true));
        zenkai_gpu::test_hooks::set(false, true);
        let rf2 = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 5,
                method: "player:renderFrame".into(),
                params: json!({ "width": 320, "height": 180 }),
                correlation_id: None,
            },
        )
        .await;
        assert!(
            rf2.ok,
            "renderFrame errored on shader failure: {:?}",
            rf2.error
        );
        let rf2v = rf2.result.unwrap();
        assert_eq!(rf2v["upscaled"], json!(false));
        assert_eq!(rf2v["width"], json!(320));
        assert_eq!(rf2v["height"], json!(180));

        // 4. Disabling releases the GPU resource; re-enabling after faults clear recovers.
        let off = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 6,
                method: "player:setUpscale".into(),
                params: json!({ "enabled": false }),
                correlation_id: None,
            },
        )
        .await;
        assert!(off.ok);
        assert!(
            state.upscaler.lock().unwrap().is_none(),
            "upscaler leaked after disable"
        );
        zenkai_gpu::test_hooks::set(false, false);
        let again = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 7,
                method: "player:setUpscale".into(),
                params: json!({ "enabled": true }),
                correlation_id: None,
            },
        )
        .await;
        assert_eq!(again.result.unwrap()["gpuInitialized"], json!(true));
        let rf3 = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 8,
                method: "player:renderFrame".into(),
                params: json!({ "width": 320, "height": 180 }),
                correlation_id: None,
            },
        )
        .await;
        assert!(rf3.ok, "renderFrame failed after recovery: {:?}", rf3.error);
        let rf3v = rf3.result.unwrap();
        assert_eq!(rf3v["upscaled"], json!(true));
        assert_eq!(rf3v["width"], json!(640));
        assert_eq!(rf3v["height"], json!(360));
    });
    zenkai_gpu::test_hooks::set(false, false);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(all(test, feature = "test-local-fixtures"))]
mod local_fixture {
    use super::*;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn ffmpeg_ts(dir: &std::path::Path, name: &str) -> Vec<u8> {
        let path = dir.join(name);
        let ok = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=160x90:rate=12",
                "-t",
                "1",
                "-c:v",
                "mpeg2video",
                "-f",
                "mpegts",
                path.to_str().unwrap(),
            ])
            .status()
            .unwrap()
            .success();
        assert!(ok, "ffmpeg TS fixture generation failed");
        std::fs::read(&path).unwrap()
    }

    async fn serve(listener: TcpListener, hls: Vec<u8>, movie: Vec<u8>, hits: Arc<AtomicUsize>) {
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let hls = hls.clone();
            let movie = movie.clone();
            let hits = Arc::clone(&hits);
            tokio::spawn(async move {
                let mut buf = [0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_string();
                let json = |v: serde_json::Value| {
                    let body = v.to_string();
                    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body)
                };
                let bytes = |body: &[u8]| {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .into_bytes()
                    .into_iter()
                    .chain(body.iter().copied())
                    .collect::<Vec<u8>>()
                };
                let resp: Vec<u8> = if path.starts_with("/api/stream") {
                    let server = path
                        .split("server=")
                        .nth(1)
                        .unwrap_or("hls")
                        .split('&')
                        .next()
                        .unwrap_or("hls");
                    let target = if server == "file" {
                        format!("http://127.0.0.1:{port}/movie.mp4")
                    } else if server == "slow" {
                        format!("http://127.0.0.1:{port}/slow.m3u8")
                    } else {
                        format!("http://127.0.0.1:{port}/index.m3u8")
                    };
                    json(json!({ "streamUrl": target, "server": server, "audio": "sub", "format": "hls" })).into_bytes()
                } else if path == "/index.m3u8" {
                    bytes(
                        b"#EXTM3U\n#EXTINF:1.0,\nseg0.ts\n#EXTINF:1.0,\nseg1.ts\n#EXT-X-ENDLIST\n",
                    )
                } else if path == "/slow.m3u8" {
                    bytes(
                        b"#EXTM3U\n#EXTINF:1.0,\nseg0.ts\n#EXTINF:9.0,\nslow.ts\n#EXT-X-ENDLIST\n",
                    )
                } else if path == "/seg0.ts" || path == "/seg1.ts" {
                    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                    bytes(&hls)
                } else if path == "/slow.ts" {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    bytes(&hls)
                } else if path == "/movie.mp4" {
                    let range = req
                        .lines()
                        .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                        .and_then(|l| l.split('=').nth(1))
                        .and_then(|s| s.split('-').next().unwrap_or("0").parse::<usize>().ok())
                        .unwrap_or(0);
                    if range > 0 {
                        let start = range.min(movie.len());
                        let part = &movie[start..];
                        let end = movie.len().saturating_sub(1);
                        format!(
                            "HTTP/1.1 206 Partial Content\r\nETag: \"movie-v1\"\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            movie.len(),
                            part.len()
                        )
                        .into_bytes()
                        .into_iter()
                        .chain(part.iter().copied())
                        .collect::<Vec<u8>>()
                    } else {
                        hits.fetch_add(1, Ordering::SeqCst);
                        let half = movie.len() / 2;
                        // First attempt drops the connection mid-body to simulate interruption.
                        if hits.load(Ordering::SeqCst) == 1 {
                            format!("HTTP/1.1 200 OK\r\nETag: \"movie-v1\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", movie.len()).into_bytes()
                                    .into_iter().chain(movie[..half].iter().copied()).collect::<Vec<u8>>()
                        } else {
                            format!("HTTP/1.1 200 OK\r\nETag: \"movie-v1\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", movie.len()).into_bytes()
                                    .into_iter().chain(movie.iter().copied()).collect::<Vec<u8>>()
                        }
                    }
                } else {
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_vec()
                };
                let _ = sock.write_all(&resp).await;
                let _ = sock.flush().await;
            });
        }
    }

    async fn dispatch(
        state: &Arc<BridgeState>,
        id: u64,
        method: &str,
        params: serde_json::Value,
    ) -> BridgeResponse {
        dispatch_bridge(
            Arc::clone(state),
            BridgeRequest {
                id,
                method: method.into(),
                params,
                correlation_id: None,
            },
        )
        .await
    }

    async fn wait_status(state: &Arc<BridgeState>, id: &str, want: &str) -> bool {
        for _ in 0..300 {
            let list = state
                .storage
                .lock()
                .unwrap()
                .list_downloads()
                .unwrap_or_default();
            if list.iter().any(|d| d.id == id && d.status == want) {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        false
    }

    #[test]
    fn ui_download_flow_hls_progress_cancel_retry_sqlite_and_playback() {
        let _hook_guard = TEST_HOOK_LOCK.lock().unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let state = BridgeState::new_in_memory().unwrap();
        let dir = std::env::temp_dir().join(format!("zenkai_dl_ui_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let hls = ffmpeg_ts(&dir, "seg.ts");
        let movie = hls.clone();
        let hits = Arc::new(AtomicUsize::new(0));

        rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let srv = tokio::spawn(serve(
                listener,
                hls.clone(),
                movie.clone(),
                Arc::clone(&hits),
            ));
            zenkai_api::test_hooks::set_api_base(Some(format!("http://127.0.0.1:{port}")));
            zenkai_core::test_hooks::allow_local(true);
            zenkai_media::test_hooks::allow_local(true);
            let dl = dir.join("downloads");
            let set = dispatch(
                &state,
                1,
                "settings:set",
                json!({ "downloadDir": dl.to_str().unwrap() }),
            )
            .await;
            assert!(set.ok, "settings:set failed: {:?}", set.error);

            let start = dispatch(
                &state,
                2,
                "downloads:start",
                json!({
                    "id": "hls_flow", "name": "Fixture Episode", "anilistId": 21,
                    "episode": 1, "audio": "sub", "server": "slow"
                }),
            )
            .await;
            assert!(start.ok, "downloads:start failed: {:?}", start.error);

            // Real progress must reach SQLite while bytes are still arriving.
            let mut saw_progress = false;
            for _ in 0..100 {
                let list = state
                    .storage
                    .lock()
                    .unwrap()
                    .list_downloads()
                    .unwrap_or_default();
                if let Some(r) = list.iter().find(|d| d.id == "hls_flow") {
                    if r.bytes > 0 {
                        saw_progress = true;
                        break;
                    }
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            assert!(saw_progress, "no real download progress recorded in SQLite");

            // Cancellation while the second (slow) segment is in flight.
            let paused = dispatch(&state, 3, "downloads:pause", json!({ "id": "hls_flow" })).await;
            assert!(paused.ok);
            assert!(
                wait_status(&state, "hls_flow", "paused").await,
                "cancel did not pause"
            );
            let rec = state
                .storage
                .lock()
                .unwrap()
                .list_downloads()
                .unwrap()
                .into_iter()
                .find(|d| d.id == "hls_flow")
                .unwrap();
            assert!(
                rec.output_path.is_none(),
                "cancelled download must not be marked complete"
            );
            let part = dl.join("Fixture_Episode_ep1.mp4.part");
            assert!(part.exists(), "partial file should remain for retry");

            // Retry must complete and produce the exact concatenated bytes.
            let retry = dispatch(&state, 4, "downloads:retry", json!({ "id": "hls_flow" })).await;
            assert!(retry.ok, "retry failed: {:?}", retry.error);
            assert!(
                wait_status(&state, "hls_flow", "done").await,
                "retry did not finish"
            );
            let rec = state
                .storage
                .lock()
                .unwrap()
                .list_downloads()
                .unwrap()
                .into_iter()
                .find(|d| d.id == "hls_flow")
                .unwrap();
            let out = std::path::PathBuf::from(rec.output_path.clone().unwrap());
            assert!(out.is_file());
            assert_eq!(
                std::fs::read(&out).unwrap(),
                [hls.as_slice(), hls.as_slice()].concat()
            );
            assert_eq!(rec.bytes, (hls.len() * 2) as u64);

            // Playback of the completed local file through the real player bridge.
            let load = dispatch(
                &state,
                5,
                "player:load",
                json!({ "url": out.to_str().unwrap() }),
            )
            .await;
            assert!(
                load.ok,
                "completed download failed to load: {:?}",
                load.error
            );
            for _ in 0..60 {
                if state
                    .snapshot_player_state()
                    .and_then(|s| s["loaded"].as_bool())
                    == Some(true)
                {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            assert_eq!(
                state.snapshot_player_state().unwrap()["loaded"],
                json!(true)
            );
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            assert!(
                state.snapshot_player_state().unwrap()["position"]
                    .as_f64()
                    .unwrap_or(0.0)
                    > 0.0,
                "completed download did not play"
            );
            srv.abort();
            zenkai_media::test_hooks::allow_local(false);
            zenkai_core::test_hooks::allow_local(false);
            zenkai_api::test_hooks::set_api_base(None);
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ui_download_resume_after_interrupted_local_file_download() {
        let _hook_guard = TEST_HOOK_LOCK.lock().unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let state = BridgeState::new_in_memory().unwrap();
        let dir = std::env::temp_dir().join(format!("zenkai_dl_resume_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let movie = ffmpeg_ts(&dir, "movie.ts");

        rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let srv = tokio::spawn(serve(
                listener,
                movie.clone(),
                movie.clone(),
                Arc::new(AtomicUsize::new(0)),
            ));
            zenkai_api::test_hooks::set_api_base(Some(format!("http://127.0.0.1:{port}")));
            zenkai_core::test_hooks::allow_local(true);
            zenkai_media::test_hooks::allow_local(true);
            let dl = dir.join("downloads");
            assert!(
                dispatch(
                    &state,
                    1,
                    "settings:set",
                    json!({ "downloadDir": dl.to_str().unwrap() })
                )
                .await
                .ok
            );
            let start = dispatch(
                &state,
                2,
                "downloads:start",
                json!({
                    "id": "resume_flow", "name": "Resume Fixture", "anilistId": 21,
                    "episode": 1, "audio": "sub", "server": "file"
                }),
            )
            .await;
            assert!(start.ok);
            assert!(
                wait_status(&state, "resume_flow", "error").await,
                "mid-body interruption should surface as an error, not silent corruption"
            );
            let part = dl.join("Resume_Fixture_ep1.mp4.part");
            let partial = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            assert!(
                partial > 0 && partial < movie.len() as u64,
                "partial bytes lost: {partial}"
            );

            let retry =
                dispatch(&state, 3, "downloads:retry", json!({ "id": "resume_flow" })).await;
            assert!(retry.ok);
            assert!(
                wait_status(&state, "resume_flow", "done").await,
                "resume did not finish"
            );
            let rec = state
                .storage
                .lock()
                .unwrap()
                .list_downloads()
                .unwrap()
                .into_iter()
                .find(|d| d.id == "resume_flow")
                .unwrap();
            let out = std::path::PathBuf::from(rec.output_path.clone().unwrap());
            assert_eq!(
                std::fs::read(&out).unwrap(),
                movie,
                "resumed file corrupted"
            );
            srv.abort();
            zenkai_media::test_hooks::allow_local(false);
            zenkai_core::test_hooks::allow_local(false);
            zenkai_api::test_hooks::set_api_base(None);
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn security_and_recovery_hardening_in_bridge() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let dir = std::env::temp_dir().join(format!("zenkai_bridge_sec_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // Agent 6: Corrupt SQLite DB recovers via open_file_with_recovery
    let db_path = dir.join("zenkai.db");
    std::fs::write(&db_path, b"corrupt sqlite bytes").unwrap();
    let state = BridgeState::new_with_data_dir(Some(dir.clone())).unwrap();
    assert!(
        dir.join("zenkai.db.corrupt.bak").exists(),
        "corrupted DB must be quarantined"
    );

    rt.block_on(async {
        // Agent 5: app:installUpdate rejects caller-supplied targetPath
        let inst = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 1,
                method: "app:installUpdate".into(),
                params: json!({ "targetPath": "/tmp/evil-target" }),
                correlation_id: None,
            },
        )
        .await;
        assert!(!inst.ok);
        assert!(inst.error.as_deref().unwrap_or("").contains("disallowed"));

        // Agent 5: settings:set validates downloadDir strictly
        for bad_dir in [
            "",
            "relative/dir",
            "/etc/zenkai",
            "/tmp/../etc/evil",
            "/usr/local",
        ] {
            let r = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 2,
                    method: "settings:set".into(),
                    params: json!({ "downloadDir": bad_dir }),
                    correlation_id: None,
                },
            )
            .await;
            assert!(!r.ok, "expected downloadDir={bad_dir:?} to be rejected");
        }
        let valid_dl = dir.join("valid_downloads");
        let ok_dl = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 3,
                method: "settings:set".into(),
                params: json!({ "downloadDir": valid_dl.to_str().unwrap() }),
                correlation_id: None,
            },
        )
        .await;
        assert!(
            ok_dl.ok,
            "valid temp downloadDir rejected: {:?}",
            ok_dl.error
        );

        // Agent 5: app:openFile rejects executable extensions and +x scripts
        let sh_file = dir.join("payload.sh");
        std::fs::write(&sh_file, b"#!/bin/sh\necho hi\n").unwrap();
        let open_sh = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 4,
                method: "app:openFile".into(),
                params: json!({ "path": sh_file.to_str().unwrap() }),
                correlation_id: None,
            },
        )
        .await;
        assert!(!open_sh.ok);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let exec_bin = dir.join("sneaky_bin");
            std::fs::write(&exec_bin, b"#!/bin/sh\n").unwrap();
            let mut perms = std::fs::metadata(&exec_bin).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&exec_bin, perms).unwrap();
            let open_exec = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 5,
                    method: "app:openFile".into(),
                    params: json!({ "path": exec_bin.to_str().unwrap() }),
                    correlation_id: None,
                },
            )
            .await;
            assert!(!open_exec.ok, "executable +x file must be blocked");
        }

        // Agent 4: player:seek clamps NaN / negative values safely
        let seek_nan = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 6,
                method: "player:seek".into(),
                params: json!({ "position": "nan" }),
                correlation_id: None,
            },
        )
        .await;
        assert!(seek_nan.ok);

        // Agent 4: gpu:getDiagnostics does not hardcode vaapi/auto when hwDecode=false
        let sw_set = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 7,
                method: "settings:set".into(),
                params: json!({ "hwDecode": false, "aiUpscale": false }),
                correlation_id: None,
            },
        )
        .await;
        assert!(sw_set.ok);
        assert!(!state.ai_upscale_enabled.load(Ordering::Acquire));
        let diag = dispatch_bridge(
            Arc::clone(&state),
            BridgeRequest {
                id: 8,
                method: "gpu:getDiagnostics".into(),
                params: Value::Null,
                correlation_id: None,
            },
        )
        .await;
        assert!(diag.ok);
        assert_eq!(diag.result.unwrap()["activeDecoder"], json!("software"));
    });

    drop(state);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tmdb_response_shape_helpers_match_renderer_expectations() {
    let item = MovieItem {
        id: 42,
        media_type: "tv".into(),
        title: "Test Show".into(),
        poster: Some("https://image.tmdb.org/t/p/w500/poster.jpg".into()),
        backdrop: Some("https://image.tmdb.org/t/p/w1280/back.jpg".into()),
        year: Some("2024".into()),
        rating: Some(8.5),
        overview: "Desc".into(),
        genre_ids: vec![16],
    };
    let tmdb = movie_item_to_tmdb_json(&item);
    assert_eq!(tmdb["id"], 42);
    assert_eq!(tmdb["media_type"], "tv");
    assert_eq!(tmdb["name"], "Test Show");
    assert_eq!(tmdb["poster_path"], "/poster.jpg");
    assert_eq!(tmdb["backdrop_path"], "/back.jpg");
    assert_eq!(tmdb["first_air_date"], "2024-01-01");

    let details = MovieDetails {
        item,
        tagline: Some("Tag".into()),
        runtime: Some(24),
        status: Some("Ended".into()),
        certification: Some("TV-14".into()),
        genres: vec!["Animation".into()],
        seasons: vec![zenkai_api::MovieSeason {
            season_number: 1,
            name: "Season 1".into(),
            episode_count: 12,
        }],
        cast: vec![],
        similar: vec![],
        imdb_id: Some("tt1234567".into()),
    };
    let dj = movie_details_to_tmdb_json(&details);
    assert_eq!(dj["external_ids"]["imdb_id"], "tt1234567");
    assert_eq!(dj["seasons"][0]["season_number"], 1);
    assert_eq!(dj["genres"][0]["name"], "Animation");

    let eps = movie_episodes_to_tmdb_json(&[MovieEpisode {
        episode_number: 1,
        name: "Pilot".into(),
        overview: "First".into(),
        still: Some("https://image.tmdb.org/t/p/w500/still.jpg".into()),
        runtime: Some(24),
        air_date: Some("2024-01-01".into()),
    }]);
    assert_eq!(eps["episodes"][0]["episode_number"], 1);
    assert_eq!(eps["episodes"][0]["still_path"], "/still.jpg");
}

#[tokio::test]
async fn oauth_bridge_commands_enforce_origin_pkce_conflicts_and_storage_key_scope() {
    let state = BridgeState::new_in_memory().unwrap();

    // Untrusted origin denied on auth:beginOAuth and auth:storageGet
    let denied = dispatch_bridge_with_origin(
        Arc::clone(&state),
        BridgeRequest {
            id: 1,
            method: "auth:beginOAuth".into(),
            params: json!({ "redirectUri": "zenkai://auth/callback" }),
            correlation_id: None,
        },
        false,
    )
    .await;
    assert!(!denied.ok);
    assert_eq!(denied.error_code, Some(BridgeErrorCode::Unauthorized));

    let denied_store = dispatch_bridge_with_origin(
        Arc::clone(&state),
        BridgeRequest {
            id: 2,
            method: "auth:storageGet".into(),
            params: json!({ "key": "sb-wcvazatblggnbnrguopj-auth-token" }),
            correlation_id: None,
        },
        false,
    )
    .await;
    assert!(!denied_store.ok);
    assert_eq!(denied_store.error_code, Some(BridgeErrorCode::Unauthorized));

    // Trusted origin begins PKCE attempt
    let begun = dispatch_bridge_with_origin(
        Arc::clone(&state),
        BridgeRequest {
            id: 3,
            method: "auth:beginOAuth".into(),
            params: json!({ "redirectUri": "zenkai://auth/callback" }),
            correlation_id: None,
        },
        true,
    )
    .await;
    assert!(begun.ok, "beginOAuth failed: {:?}", begun.error);
    assert_eq!(
        begun.result.as_ref().unwrap()["redirectUri"],
        "zenkai://auth/callback"
    );

    // Duplicate sign-in attempt rejected with CONFLICT
    let dup = dispatch_bridge_with_origin(
        Arc::clone(&state),
        BridgeRequest {
            id: 4,
            method: "auth:beginOAuth".into(),
            params: json!({ "redirectUri": "zenkai://auth/callback" }),
            correlation_id: None,
        },
        true,
    )
    .await;
    assert!(!dup.ok);
    assert_eq!(dup.error_code, Some(BridgeErrorCode::Conflict));

    // Non-PKCE authorize URL rejected
    let bad_url = dispatch_bridge_with_origin(
        Arc::clone(&state),
        BridgeRequest {
            id: 5,
            method: "auth:openAuthorizeUrl".into(),
            params: json!({
                "url": "https://wcvazatblggnbnrguopj.supabase.co/auth/v1/authorize?provider=google&redirect_to=zenkai%3A%2F%2Fauth%2Fcallback"
            }),
            correlation_id: None,
        },
        true,
    )
    .await;
    assert!(!bad_url.ok);
    assert_eq!(bad_url.error_code, Some(BridgeErrorCode::SecurityViolation));

    // Non-Supabase keyring key rejected so renderer cannot read/overwrite TMDB secrets
    let bad_key = dispatch_bridge_with_origin(
        Arc::clone(&state),
        BridgeRequest {
            id: 6,
            method: "auth:storageGet".into(),
            params: json!({ "key": "tmdb_api_key" }),
            correlation_id: None,
        },
        true,
    )
    .await;
    assert!(!bad_key.ok);
    assert_eq!(bad_key.error_code, Some(BridgeErrorCode::SecurityViolation));

    // Drain buffered callback returns once then empty
    state.oauth.buffer_callback(json!({ "code": "early_123" }));
    let drained = dispatch_bridge_with_origin(
        Arc::clone(&state),
        BridgeRequest {
            id: 7,
            method: "auth:drainCallbacks".into(),
            params: json!({}),
            correlation_id: None,
        },
        true,
    )
    .await;
    assert!(drained.ok);
    assert_eq!(
        drained.result.unwrap()["callbacks"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let drained2 = dispatch_bridge_with_origin(
        Arc::clone(&state),
        BridgeRequest {
            id: 8,
            method: "auth:drainCallbacks".into(),
            params: json!({}),
            correlation_id: None,
        },
        true,
    )
    .await;
    assert!(drained2.ok);
    assert!(drained2.result.unwrap()["callbacks"]
        .as_array()
        .unwrap()
        .is_empty());

    // Cancel clears active attempt so a fresh sign-in can start
    let cancelled = dispatch_bridge_with_origin(
        Arc::clone(&state),
        BridgeRequest {
            id: 9,
            method: "auth:cancelOAuth".into(),
            params: json!({}),
            correlation_id: None,
        },
        true,
    )
    .await;
    assert!(cancelled.ok);
    assert!(!state.oauth.has_active_attempt());
}
