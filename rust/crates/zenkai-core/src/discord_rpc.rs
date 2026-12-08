use serde_json::json;

/// Frames a Discord Rich Presence IPC packet (little-endian opcode + length + UTF-8 JSON).
pub fn build_ipc_frame(opcode: u32, payload: &serde_json::Value) -> Vec<u8> {
    let body = payload.to_string().into_bytes();
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend_from_slice(&opcode.to_le_bytes());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(&body);
    frame
}

pub fn build_activity_payload(
    pid: u32,
    state: &str,
    details: Option<&str>,
    nonce: u64,
) -> serde_json::Value {
    let mut activity = json!({
        "state": state,
        "assets": {
            "large_image": "zenkai",
            "large_text": "Zenkai Desktop"
        }
    });
    if let Some(d) = details.filter(|s| !s.is_empty()) {
        activity["details"] = json!(d);
    }
    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": activity
        },
        "nonce": format!("zenkai-{nonce}")
    })
}

pub fn build_clear_payload(pid: u32, nonce: u64) -> serde_json::Value {
    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": serde_json::Value::Null
        },
        "nonce": format!("zenkai-clear-{nonce}")
    })
}

#[cfg(unix)]
fn read_ipc_reply_text(stream: &mut std::os::unix::net::UnixStream) -> Option<String> {
    use std::io::Read;
    let mut hdr = [0u8; 8];
    stream.read_exact(&mut hdr).ok()?;
    let len = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
    if len > 65536 {
        return None;
    }
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).to_string())
}

#[cfg(unix)]
fn connect_and_handshake(path: &str, app_id: &str) -> Option<std::os::unix::net::UnixStream> {
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    let mut stream = UnixStream::connect(path).ok()?;
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(400)));
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_millis(400)));
    let hs = build_ipc_frame(0, &json!({ "v": 1, "client_id": app_id }));
    stream.write_all(&hs).ok()?;
    let reply = read_ipc_reply_text(&mut stream)?;
    if reply.contains("\"code\":") && !reply.contains("\"evt\":\"READY\"") {
        return None;
    }
    Some(stream)
}

#[cfg(unix)]
fn send_on_stream_or_reconnect(
    session: &mut Option<std::os::unix::net::UnixStream>,
    sock_paths: &[String],
    app_id: &str,
    payload: &serde_json::Value,
) -> bool {
    use std::io::Write;
    let pkt = build_ipc_frame(1, payload);
    if let Some(stream) = session.as_mut() {
        if stream.write_all(&pkt).is_ok() && read_ipc_reply_text(stream).is_some() {
            return true;
        }
        *session = None;
    }
    for path in sock_paths {
        if let Some(mut stream) = connect_and_handshake(path, app_id) {
            if stream.write_all(&pkt).is_ok() {
                let _ = read_ipc_reply_text(&mut stream);
                *session = Some(stream);
                return true;
            }
        }
    }
    false
}

enum RpcCommand {
    Send {
        app_id: String,
        payload: serde_json::Value,
    },
    Shutdown,
}

fn rpc_worker() -> &'static std::sync::mpsc::Sender<RpcCommand> {
    static WORKER: std::sync::OnceLock<std::sync::mpsc::Sender<RpcCommand>> =
        std::sync::OnceLock::new();
    WORKER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<RpcCommand>();
        std::thread::spawn(move || {
            #[cfg(unix)]
            let mut session: Option<std::os::unix::net::UnixStream> = None;
            while let Ok(cmd) = rx.recv() {
                match cmd {
                    RpcCommand::Send { app_id, payload } => {
                        #[cfg(unix)]
                        {
                            let base = std::env::var("XDG_RUNTIME_DIR")
                                .or_else(|_| std::env::var("TMPDIR"))
                                .unwrap_or_else(|_| "/tmp".to_string());
                            let paths: Vec<String> =
                                (0..=4).map(|i| format!("{base}/discord-ipc-{i}")).collect();
                            let _ = send_on_stream_or_reconnect(
                                &mut session,
                                &paths,
                                &app_id,
                                &payload,
                            );
                        }
                        #[cfg(not(unix))]
                        {
                            let _ = (app_id, payload);
                        }
                    }
                    RpcCommand::Shutdown => {
                        #[cfg(unix)]
                        {
                            session = None;
                        }
                    }
                }
            }
        });
        tx
    })
}

fn next_nonce() -> u64 {
    static NONCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NONCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Closes any open Discord IPC session cleanly on application shutdown.
pub fn shutdown_presence() {
    let _ = rpc_worker().send(RpcCommand::Shutdown);
}

/// Non-blocking best-effort Discord Rich Presence emission over local IPC socket.
/// Respects `rpc_enabled` and `ZENKAI_DISCORD_APP_ID`; silently no-ops if Discord is absent.
pub fn emit_presence(rpc_enabled: bool, state: &str, details: Option<&str>) {
    if !rpc_enabled {
        return;
    }
    let Ok(app_id) = std::env::var("ZENKAI_DISCORD_APP_ID") else {
        return;
    };
    let app_id = app_id.trim().to_string();
    if app_id.is_empty() {
        return;
    }
    let payload = build_activity_payload(std::process::id(), state, details, next_nonce());
    let _ = rpc_worker().send(RpcCommand::Send { app_id, payload });
}

/// Clears Discord Rich Presence activity on pause/stop/exit.
pub fn clear_presence(rpc_enabled: bool) {
    if !rpc_enabled {
        return;
    }
    let Ok(app_id) = std::env::var("ZENKAI_DISCORD_APP_ID") else {
        return;
    };
    let app_id = app_id.trim().to_string();
    if app_id.is_empty() {
        return;
    }
    let payload = build_clear_payload(std::process::id(), next_nonce());
    let _ = rpc_worker().send(RpcCommand::Send { app_id, payload });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_discord_ipc_handshake_and_activity_cleanly() {
        let p = build_activity_payload(4242, "Watching Episode 1", Some("One Piece"), 7);
        assert_eq!(p["cmd"], "SET_ACTIVITY");
        assert_eq!(p["args"]["pid"], 4242);
        assert_eq!(p["args"]["activity"]["state"], "Watching Episode 1");
        assert_eq!(p["args"]["activity"]["details"], "One Piece");

        let clr = build_clear_payload(4242, 8);
        assert_eq!(clr["cmd"], "SET_ACTIVITY");
        assert!(clr["args"]["activity"].is_null());

        let frame = build_ipc_frame(1, &p);
        assert_eq!(u32::from_le_bytes(frame[0..4].try_into().unwrap()), 1);
        let len = u32::from_le_bytes(frame[4..8].try_into().unwrap()) as usize;
        assert_eq!(frame.len(), 8 + len);
    }

    #[cfg(unix)]
    #[test]
    fn discord_ipc_connect_update_reconnect_clear_and_shutdown() {
        use std::io::{Read, Write};
        use std::os::unix::net::UnixListener;

        let sock =
            std::env::temp_dir().join(format!("zenkai_discord_mock_{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&sock);
        let listener = UnixListener::bind(&sock).unwrap();

        let server = std::thread::spawn(move || {
            for conn_idx in 0..2 {
                let (mut s, _) = listener.accept().unwrap();
                let mut hdr = [0u8; 8];
                s.read_exact(&mut hdr).unwrap();
                let len = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
                let mut body = vec![0u8; len];
                s.read_exact(&mut body).unwrap();
                let reply = build_ipc_frame(1, &json!({ "evt": "READY" }));
                s.write_all(&reply).unwrap();

                s.read_exact(&mut hdr).unwrap();
                let len = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
                let mut body = vec![0u8; len];
                s.read_exact(&mut body).unwrap();
                if conn_idx == 0 {
                    drop(s);
                } else {
                    let ok_reply = build_ipc_frame(1, &json!({ "cmd": "SET_ACTIVITY" }));
                    s.write_all(&ok_reply).unwrap();
                }
            }
        });

        let paths = vec![sock.to_string_lossy().to_string()];
        let mut session = None;
        let p1 = build_activity_payload(1, "Watching Ep 1", Some("One Piece"), 1);
        assert!(send_on_stream_or_reconnect(
            &mut session,
            &paths,
            "1234567890",
            &p1
        ));
        assert!(session.is_some());

        let p2 = build_clear_payload(1, 2);
        assert!(send_on_stream_or_reconnect(
            &mut session,
            &paths,
            "1234567890",
            &p2
        ));

        let _ = server.join();
        let _ = std::fs::remove_file(&sock);
    }
}
