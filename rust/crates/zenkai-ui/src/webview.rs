use crate::bridge::{dispatch_bridge, BridgeRequest, BridgeResponse, BridgeState};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::http::{header::CONTENT_TYPE, Response, StatusCode};
use wry::WebViewBuilder;
use zenkai_api::proxy_fetch_asset;
use zenkai_core::discord_rpc::shutdown_presence;
use zenkai_core::os_hooks::{
    single_instance_socket_path, start_linux_tray, start_power_pause_listener,
    start_single_instance_listener, InstanceEvent, PowerEvent, TrayEvent,
};
use zenkai_core::platform::DeepLinkAction;
use zenkai_core::validate_external_url;

#[derive(Debug)]
pub enum UserEvent {
    BridgeReply(BridgeResponse),
    EmitEvent {
        name: String,
        payload: serde_json::Value,
    },
    Tray(TrayEvent),
    Instance(InstanceEvent),
    Power(PowerEvent),
    TakeScreenshot(PathBuf),
    Quit,
}

pub fn resolve_web_dist_dir_with(
    env_dir: Option<&str>,
    exe_path: Option<&Path>,
    manifest_dir: &Path,
    cwd: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(dir) = env_dir.filter(|s| !s.trim().is_empty()) {
        let p = PathBuf::from(dir);
        if p.join("index.html").is_file() {
            return Some(p);
        }
        return None;
    }
    if let Some(exe) = exe_path {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("renderer");
            if sibling.join("index.html").is_file() {
                return Some(sibling);
            }
            let share = dir.join("../share/zenkai-desktop/renderer");
            if share.join("index.html").is_file() {
                return Some(share);
            }
        }
    }
    let manifest_out = manifest_dir.join("../../../out/renderer");
    if manifest_out.join("index.html").is_file() {
        return Some(manifest_out);
    }
    if let Some(cwd_dir) = cwd {
        let out = cwd_dir.join("out/renderer");
        if out.join("index.html").is_file() {
            return Some(out);
        }
    }
    None
}

pub fn resolve_web_dist_dir() -> Option<PathBuf> {
    let env_dir = std::env::var("ZENKAI_WEB_DIR").ok();
    let exe = std::env::current_exe().ok();
    let cwd = std::env::current_dir().ok();
    resolve_web_dist_dir_with(
        env_dir.as_deref(),
        exe.as_deref(),
        Path::new(env!("CARGO_MANIFEST_DIR")),
        cwd.as_deref(),
    )
}

fn mime_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

fn serve_static_asset(web_root: &Path, uri_path: &str) -> Response<Cow<'static, [u8]>> {
    let normalized = if let Some(idx) = uri_path.find("/assets/") {
        &uri_path[idx + 1..]
    } else {
        uri_path.trim_start_matches('/')
    };
    let rel = normalized;
    let candidate = if rel.is_empty() {
        web_root.join("index.html")
    } else {
        web_root.join(rel)
    };

    let resolved = match (
        std::fs::canonicalize(web_root),
        std::fs::canonicalize(&candidate),
    ) {
        (Ok(root_canon), Ok(file_canon))
            if file_canon.starts_with(&root_canon) && file_canon.is_file() =>
        {
            file_canon
        }
        _ => {
            // SPA fallback: routes without a file extension serve index.html
            web_root.join("index.html")
        }
    };

    match std::fs::read(&resolved) {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(CONTENT_TYPE, mime_for_path(&resolved))
            .body(Cow::Owned(bytes))
            .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[] as &[u8]))),
        Err(_) => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header(CONTENT_TYPE, "text/plain; charset=utf-8")
            .body(Cow::Borrowed(b"Not Found" as &[u8]))
            .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[] as &[u8]))),
    }
}

pub fn build_init_script(disable_startup_update_check: bool) -> String {
    let platform = match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        _ => "linux",
    };
    let disable_flag = if disable_startup_update_check {
        "true"
    } else {
        "false"
    };
    let dismiss_modals = if std::env::var("ZENKAI_DISMISS_MODALS").as_deref() == Ok("1") {
        "true"
    } else {
        "false"
    };

    format!(
        r#"
(function() {{
  try {{
    sessionStorage.setItem("zenkai_shield_token", "desktop-session-token");
    sessionStorage.setItem("zenkai_shield_exp", String(Date.now() + 315360000000));
  }} catch (_e) {{}}

  let nextId = 1;
  const pending = new Map();
  const listeners = new Map();

  window.__zenkaiResolve = function(resp) {{
    const entry = pending.get(resp.id);
    if (!entry) return;
    pending.delete(resp.id);
    if (resp.ok) entry.resolve(resp.result);
    else entry.reject(new Error(resp.error || "Bridge error"));
  }};

  window.__zenkaiEmit = function(name, payload) {{
    const set = listeners.get(name);
    if (!set) return;
    set.forEach((cb) => {{
      try {{ cb(payload); }} catch (_e) {{}}
    }});
  }};

  function invoke(method, params) {{
    return new Promise((resolve, reject) => {{
      const id = nextId++;
      pending.set(id, {{ resolve, reject }});
      window.ipc.postMessage(JSON.stringify({{ id, method, params: params ?? null }}));
    }});
  }}

  function on(name, cb) {{
    if (!listeners.has(name)) listeners.set(name, new Set());
    listeners.get(name).add(cb);
    return () => {{
      const set = listeners.get(name);
      if (set) set.delete(cb);
    }};
  }}

  window.zenkai = {{
    isDesktop: true,
    platform: "{platform}",
    settings: {{
      get: () => invoke("settings:get"),
      set: (patch) => invoke("settings:set", patch),
      pickDownloadDir: () => invoke("settings:pickDownloadDir"),
    }},
    downloads: {{
      start: (p) => invoke("downloads:start", p),
      resolve: (p) => invoke("downloads:resolve", p),
      list: () => invoke("downloads:list"),
      remove: (id) => invoke("downloads:remove", {{ id }}),
      pause: (id) => invoke("downloads:pause", {{ id }}),
      resume: (id) => invoke("downloads:resume", {{ id }}),
      retry: (id) => invoke("downloads:retry", {{ id }}),
      storage: () => invoke("downloads:storage"),
    }},
    rpc: {{
      set: (p) => invoke("rpc:set", p),
      clear: () => invoke("rpc:clear"),
    }},
    app: {{
      version: () => invoke("app:version"),
      checkUpdate: () => invoke("app:checkUpdate"),
      startUpdateDownload: () => invoke("app:startUpdateDownload"),
      installUpdate: () => invoke("app:installUpdate"),
      diagnostics: () => invoke("app:updateDiagnostics"),
      openFile: (path) => invoke("app:openFile", {{ path }}),
      loadWebPortal: () => {{}},
      onStatus: (cb) => on("updater:status", cb),
      flags: {{ disableStartupUpdateCheck: {disable_flag} }},
    }},
    gpu: {{
      getDiagnostics: () => invoke("gpu:getDiagnostics"),
    }},
    system: {{
      openExternal: (url) => invoke("system:openExternal", {{ url }}),
    }},
    tmdb: {{
      status: () => invoke("tmdb:status"),
      setCredentials: (credential) => invoke("tmdb:setCredentials", {{ credential }}),
      clearCredentials: () => invoke("tmdb:clearCredentials"),
    }},
    player: {{
      load: (url, referer, opts) => invoke("player:load", Object.assign({{ url, referer }}, opts || {{}})),
      play: () => invoke("player:play"),
      pause: () => invoke("player:pause"),
      close: () => invoke("player:close"),
      seek: (position) => invoke("player:seek", {{ position }}),
      setMuted: (muted) => invoke("player:setMuted", {{ muted }}),
      setSpeed: (speed) => invoke("player:setSpeed", {{ speed }}),
      setUpscale: (enabled) => invoke("player:setUpscale", {{ enabled }}),
      renderFrame: (width, height) => invoke("player:renderFrame", {{ width, height }}),
      addSubtitle: (url) => invoke("player:addSubtitle", {{ url }}),
      selectTrack: (kind, pref) => invoke("player:selectTrack", {{ kind, pref }}),
      state: () => invoke("player:state"),
      onState: (cb) => on("player:state", cb),
    }},
    onPlaybackPause: (cb) => on("playback:pause", () => cb()),
    onNotifyClick: (cb) => on("notify:click", cb),
    onAuthCallback: (cb) => on("auth:callback", cb),
  }};

  function rewriteProxyUrl(raw) {{
    if (typeof raw !== "string") return raw;
    if (raw.startsWith("https://zenkaii.pages.dev/proxy?")) {{
      return "zenkai-app://localhost/__proxy?" + raw.slice("https://zenkaii.pages.dev/proxy?".length);
    }}
    if (raw.startsWith("/proxy?")) {{
      return "zenkai-app://localhost/__proxy?" + raw.slice("/proxy?".length);
    }}
    if (raw.startsWith("https://novelfire.net/")) {{
      return "zenkai-app://localhost/__proxy?url=" + encodeURIComponent(raw) + "&referer=" + encodeURIComponent("https://novelfire.net/");
    }}
    return raw;
  }}

  const imgSrcDesc = Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, "src");
  if (imgSrcDesc && imgSrcDesc.set) {{
    Object.defineProperty(HTMLImageElement.prototype, "src", {{
      configurable: true,
      enumerable: true,
      get: imgSrcDesc.get,
      set: function(val) {{
        return imgSrcDesc.set.call(this, rewriteProxyUrl(val));
      }},
    }});
  }}
  const origSetAttr = Element.prototype.setAttribute;
  Element.prototype.setAttribute = function(name, val) {{
    if (this instanceof HTMLImageElement && String(name).toLowerCase() === "src") {{
      return origSetAttr.call(this, name, rewriteProxyUrl(val));
    }}
    return origSetAttr.call(this, name, val);
  }};

  const origFetch = window.fetch.bind(window);
  window.fetch = async function(input, init) {{
    try {{
      const rawUrl = typeof input === "string" ? input : (input && input.url) || "";
      const rewrittenProxy = rewriteProxyUrl(rawUrl);
      if (rewrittenProxy !== rawUrl) {{
        return origFetch(rewrittenProxy, init);
      }}
      let apiPath = null;
      if (rawUrl.startsWith("https://zenkaii.pages.dev/api/")) {{
        apiPath = rawUrl.slice("https://zenkaii.pages.dev".length);
      }} else if (rawUrl.startsWith("zenkai-app://localhost/api/")) {{
        apiPath = rawUrl.slice("zenkai-app://localhost".length);
      }} else if (rawUrl.startsWith("/api/")) {{
        apiPath = rawUrl;
      }}
      if (apiPath) {{
        try {{
          const data = await invoke("api:fetch", {{ path: apiPath }});
          return new Response(JSON.stringify(data), {{
            status: 200,
            headers: {{ "Content-Type": "application/json" }},
          }});
        }} catch (_bridgeErr) {{
          // Fall through to network only if Rust route is not mapped
        }}
      }}
    }} catch (_e) {{}}
    return origFetch(input, init);
  }};

  window.addEventListener("error", (ev) => {{
    try {{
      window.ipc.postMessage(JSON.stringify({{ id: 0, method: "debug:log", params: {{ msg: "onerror: " + (ev.message || "") + " at " + (ev.filename || "") + ":" + (ev.lineno || 0) }} }}));
    }} catch (_e) {{}}
  }});
  window.addEventListener("unhandledrejection", (ev) => {{
    try {{
      window.ipc.postMessage(JSON.stringify({{ id: 0, method: "debug:log", params: {{ msg: "unhandledrejection: " + String(ev.reason) }} }}));
    }} catch (_e) {{}}
  }});

  window.addEventListener("DOMContentLoaded", () => {{
    const mobileBanner = document.getElementById("mobileAppBanner");
    if (mobileBanner) mobileBanner.style.display = "none";
    on("playback:pause", () => {{
      const v = document.getElementById("zenkaiVideo") || document.querySelector("video.zp-v") || document.querySelector("video");
      if (v && !v.paused) v.pause();
    }});
    if ({dismiss_modals}) {{
      setTimeout(() => {{
        const btns = Array.from(document.querySelectorAll("button"));
        const c = btns.find((b) => b.textContent && b.textContent.trim() === "Continue");
        if (c) c.click();
      }}, 1200);
    }}
  }});
}})();
"#
    )
}

pub fn run_webview_app(
    initial_route: Option<String>,
    disable_startup_update_check: bool,
) -> anyhow::Result<()> {
    let web_dir = resolve_web_dist_dir().ok_or_else(|| {
        anyhow::anyhow!(
            "Could not locate Zenkai web frontend assets (out/renderer/index.html). Run `pnpm build` first or set ZENKAI_WEB_DIR."
        )
    })?;

    let state = BridgeState::new()?;
    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?,
    );

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let win_w: f64 = std::env::var("ZENKAI_WINDOW_WIDTH")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1280.0);
    let win_h: f64 = std::env::var("ZENKAI_WINDOW_HEIGHT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(800.0);

    let window = WindowBuilder::new()
        .with_title("Zenkai Desktop")
        .with_inner_size(LogicalSize::new(win_w, win_h))
        .with_min_inner_size(LogicalSize::new(960.0, 640.0))
        .build(&event_loop)?;

    // Linux Tray
    if let Some(rx) = start_linux_tray() {
        let tray_proxy = proxy.clone();
        std::thread::spawn(move || {
            while let Ok(ev) = rx.recv() {
                let _ = tray_proxy.send_event(UserEvent::Tray(ev));
            }
        });
    }

    // Single-instance deep-link listener
    if let Some(rx) = start_single_instance_listener(single_instance_socket_path()) {
        let dl_proxy = proxy.clone();
        std::thread::spawn(move || {
            while let Ok(ev) = rx.recv() {
                let _ = dl_proxy.send_event(UserEvent::Instance(ev));
            }
        });
    }

    // System sleep/wake watcher
    if let Some(rx) = start_power_pause_listener() {
        let sleep_proxy = proxy.clone();
        std::thread::spawn(move || {
            while let Ok(ev) = rx.recv() {
                let _ = sleep_proxy.send_event(UserEvent::Power(ev));
            }
        });
    }

    let start_url = "zenkai-app://localhost/".to_string();
    let nav_script = initial_route
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty() && *r != "/")
        .map(|r| {
            let target = if r.starts_with('/') {
                r.to_string()
            } else {
                format!("/{r}")
            };
            format!(
                "\nwindow.addEventListener('DOMContentLoaded', () => {{ window.history.replaceState(null, '', {}); window.dispatchEvent(new PopStateEvent('popstate')); }});",
                serde_json::to_string(&target).unwrap_or_else(|_| "\"/\"".into())
            )
        })
        .unwrap_or_default();
    let full_init_script = format!(
        "{}{}",
        build_init_script(disable_startup_update_check),
        nav_script
    );

    let (ev_tx, mut ev_rx) = tokio::sync::mpsc::unbounded_channel::<(String, serde_json::Value)>();
    state.set_event_sender(ev_tx);
    let ev_proxy = proxy.clone();
    rt.spawn(async move {
        while let Some((name, payload)) = ev_rx.recv().await {
            let _ = ev_proxy.send_event(UserEvent::EmitEvent { name, payload });
        }
    });

    let ipc_rt = Arc::clone(&rt);
    let ipc_state = Arc::clone(&state);
    let ipc_proxy = proxy.clone();

    let proto_rt = Arc::clone(&rt);
    let proto_state = Arc::clone(&state);
    let builder = WebViewBuilder::new()
        .with_asynchronous_custom_protocol("zenkai-app".into(), move |_id, request, responder| {
            let uri_path = request.uri().path().to_string();
            if uri_path == "/__player-frame" {
                // Binary RGBA frame transport for the native libmpv player.
                // Raw bytes over the custom protocol (no base64/JSON) so the
                // renderer canvas loop can sustain real-time playback.
                let query_str = request.uri().query().unwrap_or("").to_string();
                let st = Arc::clone(&proto_state);
                let rt_c = Arc::clone(&proto_rt);
                rt_c.spawn_blocking(move || {
                    let (mut w, mut h) = (0u32, 0u32);
                    if let Ok(u) =
                        url::Url::parse(&format!("https://zenkai.local/__player-frame?{query_str}"))
                    {
                        for (k, v) in u.query_pairs() {
                            if k == "width" {
                                w = v.parse().unwrap_or(0);
                            } else if k == "height" {
                                h = v.parse().unwrap_or(0);
                            }
                        }
                    }
                    // Bound per-frame memory; the renderer canvas is at most 1080p.
                    let w = w.clamp(16, 1920);
                    let h = h.clamp(16, 1080);
                    let resp = match st.render_player_frame(w, h) {
                        Ok(f) => Response::builder()
                            .status(StatusCode::OK)
                            .header(CONTENT_TYPE, "application/octet-stream")
                            .header("Access-Control-Allow-Origin", "*")
                            .header("X-Zenkai-Frame-W", f.width.to_string())
                            .header("X-Zenkai-Frame-H", f.height.to_string())
                            .header("X-Zenkai-Upscaled", if f.upscaled { "1" } else { "0" })
                            .header(
                                "X-Zenkai-Gpu-Ms",
                                f.gpu_ms.map(|v| v.to_string()).unwrap_or_default(),
                            )
                            .body(Cow::Owned(f.rgba))
                            .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[] as &[u8]))),
                        Err(_) => Response::builder()
                            .status(StatusCode::SERVICE_UNAVAILABLE)
                            .header(CONTENT_TYPE, "text/plain; charset=utf-8")
                            .header("Access-Control-Allow-Origin", "*")
                            .body(Cow::Borrowed(b"player frame unavailable" as &[u8]))
                            .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[] as &[u8]))),
                    };
                    responder.respond(resp);
                });
                return;
            }
            if uri_path == "/__proxy" {
                let query_str = request.uri().query().unwrap_or("").to_string();
                let rt_c = Arc::clone(&proto_rt);
                rt_c.spawn(async move {
                    let parsed =
                        url::Url::parse(&format!("https://zenkai.local/__proxy?{query_str}"));
                    let mut target = String::new();
                    let mut referer: Option<String> = None;
                    if let Ok(u) = parsed {
                        for (k, v) in u.query_pairs() {
                            if k == "url" {
                                target = v.into_owned();
                            } else if k == "referer" {
                                referer = Some(v.into_owned());
                            }
                        }
                    }
                    let resp = match proxy_fetch_asset(&target, referer.as_deref()).await {
                        Ok((bytes, ctype)) => Response::builder()
                            .status(StatusCode::OK)
                            .header(CONTENT_TYPE, ctype)
                            .header("Access-Control-Allow-Origin", "*")
                            .body(Cow::Owned(bytes))
                            .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[] as &[u8]))),
                        Err(_) => Response::builder()
                            .status(StatusCode::BAD_GATEWAY)
                            .header(CONTENT_TYPE, "text/plain; charset=utf-8")
                            .body(Cow::Borrowed(b"Proxy fetch failed" as &[u8]))
                            .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[] as &[u8]))),
                    };
                    responder.respond(resp);
                });
                return;
            }
            responder.respond(serve_static_asset(&web_dir, &uri_path));
        })
        .with_initialization_script(full_init_script)
        .with_ipc_handler(move |msg| {
            let raw = msg.body();
            let req: BridgeRequest = match serde_json::from_str(raw) {
                Ok(r) => r,
                Err(e) => {
                    tracing::warn!("Invalid bridge IPC payload: {e}");
                    return;
                }
            };
            let rt_c = Arc::clone(&ipc_rt);
            let st_c = Arc::clone(&ipc_state);
            let px_c = ipc_proxy.clone();
            rt_c.spawn(async move {
                let resp = dispatch_bridge(st_c, req).await;
                let _ = px_c.send_event(UserEvent::BridgeReply(resp));
            });
        })
        .with_navigation_handler(|uri| {
            uri.starts_with("zenkai-app://localhost/") || uri == "about:blank"
        })
        .with_new_window_req_handler(|uri, _features| {
            if validate_external_url(&uri).is_ok() {
                #[cfg(target_os = "linux")]
                let _ = std::process::Command::new("xdg-open").arg(&uri).spawn();
                #[cfg(target_os = "macos")]
                let _ = std::process::Command::new("open").arg(&uri).spawn();
                #[cfg(target_os = "windows")]
                let _ = std::process::Command::new("cmd")
                    .args(["/C", "start", "", &uri])
                    .spawn();
            }
            wry::NewWindowResponse::Deny
        })
        .with_url(&start_url);

    // Real libmpv state synchronization pump (emits "player:state" when MpvEngine is active)
    {
        let mpv_state = Arc::clone(&state);
        let mpv_proxy = proxy.clone();
        rt.spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_millis(250));
            loop {
                interval.tick().await;
                if let Some(payload) = mpv_state.snapshot_player_state() {
                    if mpv_proxy
                        .send_event(UserEvent::EmitEvent {
                            name: "player:state".to_string(),
                            payload,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }
        });
    }

    #[cfg(target_os = "linux")]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let vbox = window
            .default_vbox()
            .ok_or_else(|| anyhow::anyhow!("tao window missing GTK vbox"))?;
        builder.build_gtk(vbox)?
    };
    #[cfg(not(target_os = "linux"))]
    let webview = builder.build(&window)?;

    // Real libmpv state synchronization pump (emits "player:state" when MpvEngine is active)
    {
        let mpv_state = Arc::clone(&state);
        let mpv_proxy = proxy.clone();
        rt.spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_millis(250));
            loop {
                interval.tick().await;
                if let Some(payload) = mpv_state.snapshot_player_state() {
                    if mpv_proxy
                        .send_event(UserEvent::EmitEvent {
                            name: "player:state".to_string(),
                            payload,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }
        });
    }

    #[cfg(target_os = "linux")]
    if let Ok(shot_path) = std::env::var("ZENKAI_SCREENSHOT_PATH") {
        let delay_ms: u64 = std::env::var("ZENKAI_SCREENSHOT_DELAY_MS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(4000);
        let shot_proxy = proxy.clone();
        let path_buf = PathBuf::from(shot_path);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            let _ = shot_proxy.send_event(UserEvent::TakeScreenshot(path_buf));
        });
    }

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                state.pause_active_mpv();
                shutdown_presence();
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(ue) => match ue {
                UserEvent::BridgeReply(resp) => {
                    if let Ok(json_str) = serde_json::to_string(&resp) {
                        let js = format!("window.__zenkaiResolve({json_str});");
                        let _ = webview.evaluate_script(&js);
                    }
                }
                UserEvent::EmitEvent { name, payload } => {
                    let js = format!(
                        "window.__zenkaiEmit({}, {});",
                        serde_json::to_string(&name).unwrap_or_else(|_| "\"\"".into()),
                        serde_json::to_string(&payload).unwrap_or_else(|_| "null".into()),
                    );
                    let _ = webview.evaluate_script(&js);
                }
                UserEvent::Tray(cmd) => match cmd {
                    TrayEvent::ShowWindow => {
                        window.set_visible(true);
                        window.set_focus();
                    }
                    TrayEvent::TogglePlayPause => {
                        state.pause_active_mpv();
                        let _ = webview
                            .evaluate_script("window.__zenkaiEmit('playback:pause', null);");
                    }
                    TrayEvent::Quit => {
                        state.pause_active_mpv();
                        shutdown_presence();
                        *control_flow = ControlFlow::Exit;
                    }
                },
                UserEvent::Instance(ev) => match ev {
                    InstanceEvent::Focus => {
                        window.set_visible(true);
                        window.set_focus();
                    }
                    InstanceEvent::DeepLink(action) => {
                        window.set_visible(true);
                        window.set_focus();
                        match action {
                            DeepLinkAction::AuthCallback { token } => {
                                let js = format!(
                                    "window.__zenkaiEmit('auth:callback', {});",
                                    serde_json::json!({ "token": token })
                                );
                                let _ = webview.evaluate_script(&js);
                            }
                            DeepLinkAction::OpenAnime { id, episode } => {
                                let target = if let Some(ep) = episode {
                                    format!("/watch/{id}?ep={ep}")
                                } else {
                                    format!("/anime/{id}")
                                };
                                let js = format!(
                                    "window.history.pushState(null, '', {}); window.dispatchEvent(new PopStateEvent('popstate'));",
                                    serde_json::to_string(&target).unwrap_or_else(|_| "\"/\"".into())
                                );
                                let _ = webview.evaluate_script(&js);
                            }
                        }
                    }
                },
                UserEvent::Power(PowerEvent::Sleep) => {
                    state.pause_active_mpv();
                    let _ =
                        webview.evaluate_script("window.__zenkaiEmit('playback:pause', null);");
                }
                UserEvent::Power(PowerEvent::Wake) => {}
                UserEvent::TakeScreenshot(path) => {
                    if std::env::var("ZENKAI_DEBUG_DOM").as_deref() == Ok("1") {
                        let _ = webview.evaluate_script(
                            "window.ipc.postMessage(JSON.stringify({ id: 0, method: 'debug:log', params: { msg: 'DOM: ' + window.location.pathname + ' | text=' + (document.body ? document.body.innerText.slice(0, 300) : 'none') } }));"
                        );
                    }
                    // Real libmpv state synchronization pump (emits "player:state" when MpvEngine is active)
    {
        let mpv_state = Arc::clone(&state);
        let mpv_proxy = proxy.clone();
        rt.spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_millis(250));
            loop {
                interval.tick().await;
                if let Some(payload) = mpv_state.snapshot_player_state() {
                    if mpv_proxy
                        .send_event(UserEvent::EmitEvent {
                            name: "player:state".to_string(),
                            payload,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }
        });
    }

    #[cfg(target_os = "linux")]
                    {
                        use webkit2gtk::WebViewExt;
                        use wry::WebViewExtUnix;
                        let wk = webview.webview();
                        let exit_proxy = proxy.clone();
                        wk.snapshot(
                            webkit2gtk::SnapshotRegion::Visible,
                            webkit2gtk::SnapshotOptions::NONE,
                            None::<&webkit2gtk::gio::Cancellable>,
                            move |res| {
                                if let Ok(surface) = res {
                                    if let Some(parent) = path.parent() {
                                        let _ = std::fs::create_dir_all(parent);
                                    }
                                    if let Ok(mut file) = std::fs::File::create(&path) {
                                        if let Ok(img) =
                                            cairo::ImageSurface::try_from(surface)
                                        {
                                            let _ = img.write_to_png(&mut file);
                                        }
                                    }
                                }
                                let _ = exit_proxy.send_event(UserEvent::Quit);
                            },
                        );
                    }
                    #[cfg(not(target_os = "linux"))]
                    {
                        let _ = path;
                        *control_flow = ControlFlow::Exit;
                    }
                }
                UserEvent::Quit => {
                    state.pause_active_mpv();
                    shutdown_presence();
                    *control_flow = ControlFlow::Exit;
                }
            },
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::resolve_web_dist_dir_with;

    #[test]
    fn resolve_web_dist_dir_prefers_exe_and_manifest_over_arbitrary_cwd() {
        let base = std::env::temp_dir().join(format!("zenkai_dist_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);

        let exe_dir = base.join("opt/zenkai");
        let exe_renderer = exe_dir.join("renderer");
        let manifest_dir = base.join("repo/rust/crates/zenkai-ui");
        let manifest_renderer = base.join("repo/out/renderer");
        let cwd_dir = base.join("random_cwd");
        let cwd_renderer = cwd_dir.join("out/renderer");
        let env_renderer = base.join("env_override");

        for d in [
            &exe_renderer,
            &manifest_renderer,
            &cwd_renderer,
            &env_renderer,
        ] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("index.html"), "<html></html>").unwrap();
        }
        std::fs::create_dir_all(&manifest_dir).unwrap();
        let exe_path = exe_dir.join("zenkai-ui");

        // 1. Explicit env override wins
        assert_eq!(
            resolve_web_dist_dir_with(
                Some(env_renderer.to_str().unwrap()),
                Some(&exe_path),
                &manifest_dir,
                Some(&cwd_dir),
            ),
            Some(env_renderer.clone())
        );

        // 2. Exe-relative packaged renderer beats arbitrary cwd/out/renderer
        assert_eq!(
            resolve_web_dist_dir_with(None, Some(&exe_path), &manifest_dir, Some(&cwd_dir)),
            Some(exe_renderer.clone())
        );

        // 3. Manifest-relative repo out/renderer beats arbitrary cwd/out/renderer
        let _ = std::fs::remove_dir_all(&exe_renderer);
        let resolved_manifest =
            resolve_web_dist_dir_with(None, Some(&exe_path), &manifest_dir, Some(&cwd_dir))
                .and_then(|p| std::fs::canonicalize(p).ok());
        assert_eq!(
            resolved_manifest,
            std::fs::canonicalize(&manifest_renderer).ok()
        );

        // 4. Incomplete/missing env override returns None cleanly
        assert_eq!(
            resolve_web_dist_dir_with(
                Some(base.join("missing").to_str().unwrap()),
                Some(&exe_path),
                &manifest_dir,
                Some(&cwd_dir),
            ),
            None
        );

        let _ = std::fs::remove_dir_all(&base);
    }
}
