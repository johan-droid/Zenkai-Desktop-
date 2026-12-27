use crate::app::{AppConfig, AppCore};
use crate::bridge::{dispatch_bridge_with_origin, BridgeRequest, BridgeResponse, BridgeState};
use crate::platform::{
    clamp_window_state, global_shortcut_supported, map_tray_event, should_pause_on_power_event,
    PowerEventDeduper, TrayAction, QUICK_SUMMON_SHORTCUT,
};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Fullscreen, WindowBuilder};
use wry::http::{header::CONTENT_TYPE, Response, StatusCode};
use wry::WebViewBuilder;
use zenkai_api::proxy_fetch_asset;
use zenkai_core::discord_rpc::shutdown_presence;
use zenkai_core::os_hooks::{
    acquire_single_instance_lock, build_default_menu_spec, route_menu_action,
    single_instance_socket_path, start_linux_tray_guarded, start_power_pause_listener_guarded,
    start_single_instance_listener, InstanceEvent, MenuAction, PowerEvent, PowerPauseGuard,
    SingleInstanceGuard, TrayEvent, TrayGuard,
};
use zenkai_core::platform::DeepLinkAction;
use zenkai_core::WindowState;

#[derive(Debug)]
pub enum UserEvent {
    BridgeReply(BridgeResponse),
    EmitEvent {
        name: String,
        payload: serde_json::Value,
    },
    SetFullscreen(bool),
    RestartApp(PathBuf),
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
            let rust_share = dir
                .join("..")
                .join(zenkai_core::updater::LINUX_SHARE_RENDERER_DIR);
            if rust_share.join("index.html").is_file() {
                return Some(rust_share);
            }
            let share = dir
                .join("..")
                .join(zenkai_core::updater::LEGACY_LINUX_SHARE_RENDERER_DIR);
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

pub fn is_allowed_navigation_uri(uri: &str) -> bool {
    if uri == "about:blank" {
        return true;
    }
    is_trusted_ipc_origin(uri)
}

/// Decodes `%XX` escapes in a URI path segment so encoded routes like `/%5f%5fproxy`
/// cannot bypass reserved-endpoint checks.
fn decode_uri_segment(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Strictly validates the sender URI of an IPC postMessage call.
/// Unlike navigation, `about:blank` and internal proxy/frame endpoints are denied.
pub fn is_trusted_ipc_origin(uri: &str) -> bool {
    let Ok(parsed) = url::Url::parse(uri) else {
        return false;
    };
    if parsed.scheme() != "zenkai-app"
        || parsed.host_str() != Some("localhost")
        || parsed.port().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return false;
    }
    let trimmed = parsed.path().trim_start_matches('/');
    let raw_first = trimmed.split('/').next().unwrap_or("");
    let decoded_first = decode_uri_segment(raw_first);
    !matches!(decoded_first.as_str(), "__proxy" | "__player-frame")
}

pub fn sanitize_proxy_content_type(raw_ctype: &str) -> Result<String, StatusCode> {
    let clean_header: String = raw_ctype
        .chars()
        .filter(|&c| c != '\r' && c != '\n' && !c.is_control())
        .collect();
    let media_type = clean_header
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if matches!(
        media_type.as_str(),
        "text/html"
            | "application/xhtml+xml"
            | "image/svg+xml"
            | "text/javascript"
            | "application/javascript"
            | "application/x-javascript"
            | "application/ecmascript"
            | "text/ecmascript"
            | "application/xml"
            | "text/xml"
    ) {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    if media_type.is_empty() {
        Ok("application/octet-stream".to_string())
    } else {
        Ok(clean_header.trim().to_string())
    }
}

pub fn validate_external_launch_uri(raw: &str) -> anyhow::Result<String> {
    zenkai_core::validate_external_launch_uri(raw).map_err(Into::into)
}

fn spawn_external_browser(safe_uri: &str) {
    #[cfg(target_os = "linux")]
    if let Ok(mut child) = std::process::Command::new("xdg-open").arg(safe_uri).spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
    #[cfg(target_os = "macos")]
    if let Ok(mut child) = std::process::Command::new("open").arg(safe_uri).spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
    #[cfg(target_os = "windows")]
    if let Ok(mut child) = std::process::Command::new("explorer.exe")
        .arg(safe_uri)
        .spawn()
    {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

fn serve_static_asset(web_root: &Path, uri_path: &str) -> Response<Cow<'static, [u8]>> {
    let normalized = if let Some(idx) = uri_path.find("/assets/") {
        &uri_path[idx + 1..]
    } else {
        uri_path.trim_start_matches('/')
    };
    let rel = normalized;
    let first_seg = rel.trim_start_matches('/').split('/').next().unwrap_or("");
    if matches!(first_seg, "__proxy" | "__player-frame" | "api") {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header(CONTENT_TYPE, "text/plain; charset=utf-8")
            .header("X-Content-Type-Options", "nosniff")
            .body(Cow::Borrowed(b"Not Found" as &[u8]))
            .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[] as &[u8])));
    }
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
            .header("X-Content-Type-Options", "nosniff")
            .body(Cow::Owned(bytes))
            .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[] as &[u8]))),
        Err(_) => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header(CONTENT_TYPE, "text/plain; charset=utf-8")
            .header("X-Content-Type-Options", "nosniff")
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
  const earlyAuthCallbacks = [];

  window.__zenkaiResolve = function(resp) {{
    const entry = pending.get(resp.id);
    if (!entry) return;
    pending.delete(resp.id);
    if (resp.ok) {{
      entry.resolve(resp.result);
    }} else {{
      const err = new Error(resp.error || "Bridge error");
      err.code = resp.errorCode || "INTERNAL";
      if (resp.correlationId) err.correlationId = resp.correlationId;
      if (err.code === "CANCELLED") err.cancelled = true;
      entry.reject(err);
    }}
  }};

  window.__zenkaiEmit = function(name, payload) {{
    const set = listeners.get(name);
    if (!set || set.size === 0) {{
      if (name === "auth:callback") {{
        if (earlyAuthCallbacks.length >= 8) earlyAuthCallbacks.shift();
        earlyAuthCallbacks.push(payload);
      }}
      return;
    }}
    set.forEach((cb) => {{
      try {{ cb(payload); }} catch (_e) {{}}
    }});
  }};

  function invoke(method, params, opts) {{
    return new Promise((resolve, reject) => {{
      const id = nextId++;
      pending.set(id, {{ resolve, reject }});
      const msg = {{ id, method, params: params ?? null }};
      if (opts && opts.correlationId) msg.correlationId = opts.correlationId;
      window.ipc.postMessage(JSON.stringify(msg));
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
    isRust: true,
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
      onProgress: (cb) => on("downloads:progress", cb),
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
      loadWebPortal: () => invoke("window:loadWebPortal"),
      onStatus: (cb) => on("updater:status", cb),
      flags: {{ disableStartupUpdateCheck: {disable_flag} }},
    }},
    ipc: {{
      cancel: (id) => invoke("ipc:cancel", {{ id }}),
    }},
    gpu: {{
      getDiagnostics: () => invoke("gpu:getDiagnostics"),
    }},
    system: {{
      openExternal: (url) => invoke("system:openExternal", {{ url }}),
    }},
    auth: {{
      beginOAuth: (opts) => invoke("auth:beginOAuth", opts || {{}}),
      openAuthorizeUrl: (url) => invoke("auth:openAuthorizeUrl", {{ url }}),
      cancelOAuth: () => invoke("auth:cancelOAuth"),
      drainCallbacks: () => invoke("auth:drainCallbacks"),
      storageGet: (key) => invoke("auth:storageGet", {{ key }}),
      storageSet: (key, value) => invoke("auth:storageSet", {{ key, value }}),
      storageRemove: (key) => invoke("auth:storageRemove", {{ key }}),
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
      setVolume: (volume) => invoke("player:setVolume", {{ volume }}),
      setFullscreen: (fullscreen) => invoke("player:setFullscreen", {{ fullscreen }}),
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
    onAuthCallback: (cb) => {{
      const unsub = on("auth:callback", cb);
      while (earlyAuthCallbacks.length > 0) {{
        const buffered = earlyAuthCallbacks.shift();
        try {{ cb(buffered); }} catch (_e) {{}}
      }}
      return unsub;
    }},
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
    let apiPath = null;
    try {{
      const rawUrl = typeof input === "string" ? input : (input && input.url) || "";
      const rewrittenProxy = rewriteProxyUrl(rawUrl);
      if (rewrittenProxy !== rawUrl) {{
        return origFetch(rewrittenProxy, init);
      }}
      if (rawUrl.startsWith("https://zenkaii.pages.dev/api/")) {{
        apiPath = rawUrl.slice("https://zenkaii.pages.dev".length);
      }} else if (rawUrl.startsWith("zenkai-app://localhost/api/")) {{
        apiPath = rawUrl.slice("zenkai-app://localhost".length);
      }} else if (rawUrl.startsWith("/api/")) {{
        apiPath = rawUrl;
      }}
    }} catch (_e) {{}}
    if (apiPath) {{
      const isReq = typeof Request !== "undefined" && input instanceof Request;
      const method = String((init && init.method) || (isReq && input.method) || "GET").toUpperCase();
      const headers = {{}};
      try {{
        const rawHdrs = (init && init.headers) || (isReq ? input.headers : undefined);
        if (rawHdrs) {{
          new Headers(rawHdrs).forEach((v, k) => {{ headers[k] = v; }});
        }}
      }} catch (_he) {{}}
      let body = null;
      if (init && init.body !== undefined && init.body !== null) {{
        body = typeof init.body === "string" ? init.body : String(init.body);
      }} else if (isReq && method !== "GET" && method !== "HEAD") {{
        try {{ body = await input.clone().text(); }} catch (_be) {{}}
      }}
      try {{
        const data = await invoke("api:fetch", {{ path: apiPath, method, headers, body }});
        return new Response(JSON.stringify(data), {{
          status: 200,
          headers: {{ "Content-Type": "application/json" }},
        }});
      }} catch (bridgeErr) {{
        return new Response(
          JSON.stringify({{ error: (bridgeErr && bridgeErr.message) || "API bridge request failed" }}),
          {{ status: 502, headers: {{ "Content-Type": "application/json" }} }}
        );
      }}
    }}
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

    // Track HTML5 <video> elements independently from native libmpv playback so
    // updater deferral uses an accurate aggregate state without clobbering.
    const activeVideos = new Set();
    let lastHtml5Playing = false;
    const syncHtml5Playback = () => {{
      for (const el of Array.from(activeVideos)) {{
        if (!el || !el.isConnected || el.paused || el.ended) {{
          activeVideos.delete(el);
        }}
      }}
      const next = activeVideos.size > 0;
      if (next !== lastHtml5Playing) {{
        lastHtml5Playing = next;
        try {{
          window.ipc.postMessage(JSON.stringify({{ id: 0, method: "playback:state", params: {{ isPlaying: next }} }}));
        }} catch (_e) {{}}
      }}
    }};
    document.addEventListener("play", (e) => {{
      if (e.target && e.target.tagName === "VIDEO") {{
        activeVideos.add(e.target);
        syncHtml5Playback();
      }}
    }}, true);
    for (const evName of ["pause", "ended", "emptied", "abort"]) {{
      document.addEventListener(evName, (e) => {{
        if (e.target && e.target.tagName === "VIDEO") {{
          activeVideos.delete(e.target);
          syncHtml5Playback();
        }}
      }}, true);
    }}
    for (const unloadEv of ["pagehide", "beforeunload"]) {{
      window.addEventListener(unloadEv, () => {{
        activeVideos.clear();
        syncHtml5Playback();
      }});
    }}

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

fn cleanup_on_exit(
    core: &AppCore,
    rt: &tokio::runtime::Runtime,
    window: &tao::window::Window,
    tray_guard: &mut Option<TrayGuard>,
    power_guard: &mut Option<PowerPauseGuard>,
    instance_guard: &mut Option<SingleInstanceGuard>,
    remove_instance_socket: bool,
) {
    // Persist latest window geometry before shutdown (best effort).
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    let pos = window
        .outer_position()
        .ok()
        .map(|p| p.to_logical::<f64>(window.scale_factor()));
    let win_state = clamp_window_state(
        &WindowState {
            x: pos.map(|p| p.x.round() as i32).unwrap_or(0),
            y: pos.map(|p| p.y.round() as i32).unwrap_or(0),
            width: size.width.round().max(0.0) as u32,
            height: size.height.round().max(0.0) as u32,
            maximized: window.is_maximized(),
        },
        960,
        640,
        3840,
        2160,
    );
    if let Ok(st) = core.bridge.storage.lock() {
        let _ = st.save_window_state(&win_state);
    }
    rt.block_on(core.shutdown());
    shutdown_presence();
    if let Some(mut g) = tray_guard.take() {
        g.shutdown();
    }
    if let Some(mut g) = power_guard.take() {
        g.shutdown();
    }
    let _ = remove_instance_socket;
    drop(instance_guard.take());
}

/// Acquires the single-instance lock (when enabled) *before* executing any
/// side-effectful runtime initialization (AppCore/SQLite, Tokio runtime, window, tray).
/// Returns `Ok(None)` without invoking `init` if another instance already holds the lock.
fn run_after_single_instance_lock<T, Acquire, Init>(
    manage_single_instance: bool,
    acquire: Acquire,
    init: Init,
) -> anyhow::Result<Option<(Option<SingleInstanceGuard>, T)>>
where
    Acquire: FnOnce() -> Option<SingleInstanceGuard>,
    Init: FnOnce() -> anyhow::Result<T>,
{
    let guard = if manage_single_instance {
        match acquire() {
            Some(g) => Some(g),
            None => return Ok(None),
        }
    } else {
        None
    };
    let initialized = init()?;
    Ok(Some((guard, initialized)))
}

pub fn run_webview_app(
    initial_route: Option<String>,
    disable_startup_update_check: bool,
    data_dir_override: Option<PathBuf>,
) -> anyhow::Result<()> {
    let web_dir = resolve_web_dist_dir().ok_or_else(|| {
        anyhow::anyhow!(
            "Could not locate Zenkai web frontend assets (out/renderer/index.html). Run `pnpm build` first or set ZENKAI_WEB_DIR."
        )
    })?;

    let is_screenshot_mode = std::env::var("ZENKAI_SCREENSHOT_PATH").is_ok();
    let manage_single_instance = data_dir_override.is_none() && !is_screenshot_mode;
    let sock_path = single_instance_socket_path();
    let Some((mut instance_guard, (core, state, rt, event_loop, proxy, window, restart_data_dir))) =
        run_after_single_instance_lock(
            manage_single_instance,
            || acquire_single_instance_lock(sock_path.clone()),
            || {
                let restart_data_dir = data_dir_override.clone();
                let data_dir = data_dir_override.unwrap_or_else(|| {
                    zenkai_core::Storage::default_db_path()
                        .parent()
                        .map(PathBuf::from)
                        .unwrap_or_else(|| PathBuf::from("."))
                });
                let enable_native_notifications =
                    std::env::var("ZENKAI_ENABLE_NATIVE_NOTIFICATIONS").as_deref() == Ok("1");
                let core = AppCore::new(AppConfig {
                    data_dir,
                    initial_route: initial_route.clone(),
                    disable_startup_update_check,
                    enable_native_notifications,
                    ..Default::default()
                })?;
                if !core.mark_initialized() {
                    anyhow::bail!("AppCore was already initialized");
                }
                let (shortcut_ok, shortcut_reason) = global_shortcut_supported();
                tracing::info!(
                    shortcut = QUICK_SUMMON_SHORTCUT.accelerator,
                    supported = shortcut_ok,
                    detail = shortcut_reason,
                    "Global shortcut capability checked"
                );
                let is_packaged = !cfg!(debug_assertions);
                let menu_spec = build_default_menu_spec(cfg!(target_os = "macos"), is_packaged);
                let devtools_allowed =
                    route_menu_action("devtools", is_packaged) == Some(MenuAction::ToggleDevTools);
                tracing::info!(
                    sections = menu_spec.len(),
                    packaged = is_packaged,
                    devtools_allowed,
                    "Default menu specification initialized"
                );
                let state: Arc<BridgeState> = Arc::clone(&core.bridge);
                let rt = Arc::new(
                    tokio::runtime::Builder::new_multi_thread()
                        .enable_all()
                        .build()?,
                );

                let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
                let proxy = event_loop.create_proxy();

                let persisted = state
                    .storage
                    .lock()
                    .ok()
                    .and_then(|st| st.load_window_state().ok())
                    .map(|ws| clamp_window_state(&ws, 960, 640, 3840, 2160))
                    .unwrap_or_default();

                let win_w: f64 = std::env::var("ZENKAI_WINDOW_WIDTH")
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(persisted.width as f64);
                let win_h: f64 = std::env::var("ZENKAI_WINDOW_HEIGHT")
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(persisted.height as f64);

                let mut win_builder = WindowBuilder::new()
                    .with_title("Zenkai Desktop")
                    .with_inner_size(LogicalSize::new(win_w, win_h))
                    .with_min_inner_size(LogicalSize::new(960.0, 640.0))
                    .with_maximized(persisted.maximized);
                if (persisted.x != 0 || persisted.y != 0)
                    && std::env::var("ZENKAI_WINDOW_WIDTH").is_err()
                    && std::env::var("ZENKAI_WINDOW_HEIGHT").is_err()
                {
                    win_builder = win_builder.with_position(LogicalPosition::new(
                        persisted.x as f64,
                        persisted.y as f64,
                    ));
                }
                let window = win_builder.build(&event_loop)?;
                Ok((core, state, rt, event_loop, proxy, window, restart_data_dir))
            },
        )?
    else {
        tracing::info!("Another Zenkai Desktop instance holds the single-instance lock");
        return Ok(());
    };

    // Linux Tray (guarded so DBus task terminates cleanly on shutdown)
    let mut tray_guard: Option<TrayGuard> = None;
    if let Some((rx, guard)) = start_linux_tray_guarded() {
        tray_guard = Some(guard);
        let tray_proxy = proxy.clone();
        std::thread::spawn(move || {
            while let Ok(ev) = rx.recv() {
                let _ = tray_proxy.send_event(UserEvent::Tray(ev));
            }
        });
    }

    // Start deep-link listener using the already-acquired single-instance lock
    if instance_guard.is_some() {
        if let Some(rx) = start_single_instance_listener(sock_path) {
            let dl_proxy = proxy.clone();
            std::thread::spawn(move || {
                while let Ok(ev) = rx.recv() {
                    let _ = dl_proxy.send_event(UserEvent::Instance(ev));
                }
            });
        }
    }

    // System sleep/wake watcher (guarded so dbus-monitor is terminated & reaped on exit)
    let mut power_guard: Option<PowerPauseGuard> = None;
    let mut power_deduper = PowerEventDeduper::new();
    if let Some((rx, guard)) = start_power_pause_listener_guarded() {
        power_guard = Some(guard);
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
            if name == "__internal:setFullscreen" {
                let fs = payload
                    .get("fullscreen")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let _ = ev_proxy.send_event(UserEvent::SetFullscreen(fs));
            } else if name == "__internal:restartApp" {
                if let Some(exe) = payload.get("exe").and_then(|v| v.as_str()) {
                    if !exe.is_empty() {
                        let _ = ev_proxy.send_event(UserEvent::RestartApp(PathBuf::from(exe)));
                    }
                }
            } else {
                let _ = ev_proxy.send_event(UserEvent::EmitEvent { name, payload });
            }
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
                        Ok((bytes, ctype)) => match sanitize_proxy_content_type(&ctype) {
                            Ok(safe_ctype) => Response::builder()
                                .status(StatusCode::OK)
                                .header(CONTENT_TYPE, safe_ctype)
                                .header("X-Content-Type-Options", "nosniff")
                                .header("Access-Control-Allow-Origin", "*")
                                .body(Cow::Owned(bytes))
                                .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[] as &[u8]))),
                            Err(status) => Response::builder()
                                .status(status)
                                .header(CONTENT_TYPE, "text/plain; charset=utf-8")
                                .header("X-Content-Type-Options", "nosniff")
                                .body(Cow::Borrowed(
                                    b"Unsupported active content type from proxy" as &[u8],
                                ))
                                .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[] as &[u8]))),
                        },
                        Err(_) => Response::builder()
                            .status(StatusCode::BAD_GATEWAY)
                            .header(CONTENT_TYPE, "text/plain; charset=utf-8")
                            .header("X-Content-Type-Options", "nosniff")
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
            let sender_uri = msg.uri().to_string();
            let trusted = is_trusted_ipc_origin(&sender_uri);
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
                let resp = dispatch_bridge_with_origin(st_c, req, trusted).await;
                let _ = px_c.send_event(UserEvent::BridgeReply(resp));
            });
        })
        .with_navigation_handler(|uri| is_allowed_navigation_uri(&uri))
        .with_new_window_req_handler(|uri, _features| {
            if let Ok(safe_uri) = validate_external_launch_uri(&uri) {
                spawn_external_browser(&safe_uri);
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
        use std::sync::atomic::{AtomicU32, AtomicU64, Ordering as AtomicOrdering};
        use tao::platform::unix::WindowExtUnix;
        use webkit2gtk::WebViewExt;
        use wry::{WebViewBuilderExtUnix, WebViewExtUnix};
        let vbox = window
            .default_vbox()
            .ok_or_else(|| anyhow::anyhow!("tao window missing GTK vbox"))?;
        let wv = builder.build_gtk(vbox)?;
        let wk = wv.webview();
        let crash_count = Arc::new(AtomicU32::new(0));
        let last_crash_ms = Arc::new(AtomicU64::new(0));
        let crash_state = Arc::clone(&state);
        wk.connect_web_process_terminated(move |view, reason| {
            crash_state
                .auth_listener_ready
                .store(false, AtomicOrdering::Release);
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let prev_ms = last_crash_ms.swap(now_ms, AtomicOrdering::Relaxed);
            let count = if now_ms.saturating_sub(prev_ms) > 30_000 {
                crash_count.store(1, AtomicOrdering::Relaxed);
                1
            } else {
                crash_count.fetch_add(1, AtomicOrdering::Relaxed) + 1
            };
            tracing::error!("WebKitGTK web process terminated (reason={reason:?}, count={count})");
            if count <= 2 {
                view.load_uri("zenkai-app://localhost/");
            } else {
                let html = format!(
                    "<!doctype html><html><body style=\"background:#09090b;color:#f4f4f5;font-family:sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0;\"><div style=\"max-width:460px;text-align:center;padding:24px;border:1px solid #27272a;border-radius:16px;background:#18181b;\"><h2 style=\"margin-top:0;\">Renderer Recovery Needed</h2><p style=\"color:#a1a1aa;font-size:14px;\">The WebKitGTK renderer process exited unexpectedly ({reason:?}).</p><button onclick=\"location.href='zenkai-app://localhost/'\" style=\"margin-top:12px;padding:10px 18px;border:0;border-radius:999px;background:#e11d48;color:#fff;font-weight:700;cursor:pointer;\">Reload Zenkai</button></div></body></html>"
                );
                view.load_html(&html, Some("zenkai-app://localhost/"));
            }
        });
        wv
    };
    #[cfg(not(target_os = "linux"))]
    let webview = builder.build(&window)?;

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
                event: WindowEvent::Resized(_),
                ..
            } => {
                if window.is_minimized() {
                    let pause_on_close = state
                        .storage
                        .lock()
                        .ok()
                        .and_then(|st| st.load_settings().ok())
                        .map(|s| s.pause_on_close)
                        .unwrap_or(true);
                    if pause_on_close {
                        state.pause_active_mpv();
                        let _ = webview
                            .evaluate_script("window.__zenkaiEmit('playback:pause', null);");
                    }
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                cleanup_on_exit(
                    &core,
                    &rt,
                    &window,
                    &mut tray_guard,
                    &mut power_guard,
                    &mut instance_guard,
                    manage_single_instance,
                );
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
                UserEvent::SetFullscreen(fs) => {
                    window.set_fullscreen(if fs {
                        Some(Fullscreen::Borderless(None))
                    } else {
                        None
                    });
                }
                UserEvent::RestartApp(exe) => {
                    // Unlink the single-instance socket and clean up mpv/dbus-monitor
                    // BEFORE spawning the updated binary.
                    cleanup_on_exit(
                        &core,
                        &rt,
                        &window,
                        &mut tray_guard,
                        &mut power_guard,
                        &mut instance_guard,
                        manage_single_instance,
                    );
                    let mut cmd = std::process::Command::new(&exe);
                    if let Some(ref d) = restart_data_dir {
                        cmd.arg("--data-dir").arg(d);
                    }
                    if let Err(e) = cmd.spawn() {
                        tracing::error!("Failed to relaunch updated binary {}: {e}", exe.display());
                    }
                    *control_flow = ControlFlow::Exit;
                }
                UserEvent::Tray(cmd) => match map_tray_event(cmd) {
                    TrayAction::FocusWindow => {
                        window.set_visible(true);
                        window.set_focus();
                    }
                    TrayAction::TogglePlayback => {
                        if state.toggle_active_mpv().is_none() {
                            let _ = webview
                                .evaluate_script("window.__zenkaiEmit('playback:pause', null);");
                        }
                    }
                    TrayAction::QuitApp => {
                        cleanup_on_exit(
                            &core,
                            &rt,
                            &window,
                            &mut tray_guard,
                            &mut power_guard,
                            &mut instance_guard,
                            manage_single_instance,
                        );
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
                            DeepLinkAction::AuthCodeCallback { code, state: cb_state } => {
                                match state.oauth.consume_auth_code(&code, cb_state.as_deref()) {
                                    Ok(payload) => {
                                        if state.auth_listener_ready.load(std::sync::atomic::Ordering::Acquire) {
                                            let js = format!(
                                                "window.__zenkaiEmit('auth:callback', {});",
                                                payload
                                            );
                                            let _ = webview.evaluate_script(&js);
                                        } else {
                                            state.oauth.buffer_callback(payload);
                                        }
                                    }
                                    Err(err) => {
                                        // Never log raw code or state values.
                                        tracing::warn!("Rejected desktop OAuth callback: {err}");
                                    }
                                }
                            }
                            DeepLinkAction::AuthError {
                                error,
                                description,
                                state: cb_state,
                            } => {
                                match state.oauth.consume_auth_error(
                                    &error,
                                    description.as_deref(),
                                    cb_state.as_deref(),
                                ) {
                                    Ok(payload) => {
                                        if state.auth_listener_ready.load(std::sync::atomic::Ordering::Acquire) {
                                            let js = format!(
                                                "window.__zenkaiEmit('auth:callback', {});",
                                                payload
                                            );
                                            let _ = webview.evaluate_script(&js);
                                        } else {
                                            state.oauth.buffer_callback(payload);
                                        }
                                    }
                                    Err(err) => {
                                        tracing::warn!(
                                            "Rejected desktop OAuth error callback: {err}"
                                        );
                                    }
                                }
                            }
                            DeepLinkAction::AuthCallback { .. } => {
                                // Native Rust desktop requires PKCE authorization codes only.
                                // Reject legacy implicit/token-in-URI payloads so persistent
                                // access/refresh tokens can never enter via custom URI schemes.
                                tracing::warn!(
                                    "Rejected legacy token-in-URI auth callback on Rust desktop (PKCE code required)"
                                );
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
                UserEvent::Power(ev) => {
                    if let Some(transition) = power_deduper.record(ev) {
                        if should_pause_on_power_event(transition) {
                            state.pause_active_mpv();
                            let _ = webview
                                .evaluate_script("window.__zenkaiEmit('playback:pause', null);");
                        }
                    }
                }
                UserEvent::TakeScreenshot(path) => {
                    if std::env::var("ZENKAI_DEBUG_DOM").as_deref() == Ok("1") {
                        let _ = webview.evaluate_script(
                            "window.ipc.postMessage(JSON.stringify({ id: 0, method: 'debug:log', params: { msg: 'DOM: ' + window.location.pathname + ' | text=' + (document.body ? document.body.innerText.slice(0, 300) : 'none') } }));"
                        );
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
                    cleanup_on_exit(
                        &core,
                        &rt,
                        &window,
                        &mut tray_guard,
                        &mut power_guard,
                        &mut instance_guard,
                        manage_single_instance,
                    );
                    *control_flow = ControlFlow::Exit;
                }
            },
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{
        build_init_script, is_allowed_navigation_uri, is_trusted_ipc_origin,
        resolve_web_dist_dir_with, run_after_single_instance_lock, sanitize_proxy_content_type,
        serve_static_asset, validate_external_launch_uri,
    };
    use wry::http::StatusCode;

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

    #[test]
    fn navigation_and_proxy_security_block_active_mimes_and_top_level_proxy() {
        assert!(is_allowed_navigation_uri("about:blank"));
        assert!(is_allowed_navigation_uri("zenkai-app://localhost/"));
        assert!(is_allowed_navigation_uri(
            "zenkai-app://localhost/watch/21?ep=1"
        ));
        assert!(!is_allowed_navigation_uri(
            "zenkai-app://localhost/__proxy?url=https://evil.test"
        ));
        assert!(!is_allowed_navigation_uri(
            "zenkai-app://localhost//__proxy?url=https://evil.test"
        ));
        assert!(!is_allowed_navigation_uri(
            "zenkai-app://localhost/__player-frame?width=100"
        ));
        assert!(!is_allowed_navigation_uri("https://example.com/"));
        assert!(!is_trusted_ipc_origin(
            "zenkai-app://localhost/%5f%5fproxy?url=x"
        ));
        assert!(!is_trusted_ipc_origin(
            "zenkai-app://localhost/%5f%5fplayer-frame"
        ));
        assert!(!is_trusted_ipc_origin("zenkai-app://localhost:8080/"));
        assert!(!is_trusted_ipc_origin("zenkai-app://user@localhost/"));
        assert!(is_trusted_ipc_origin("zenkai-app://localhost/watch/123"));

        for bad in [
            "text/html",
            "text/html; charset=utf-8",
            "application/xhtml+xml",
            "image/svg+xml",
            "text/javascript",
            "application/javascript",
            "application/ecmascript",
        ] {
            assert_eq!(
                sanitize_proxy_content_type(bad),
                Err(StatusCode::UNSUPPORTED_MEDIA_TYPE),
                "expected rejection for {bad}"
            );
        }
        assert_eq!(
            sanitize_proxy_content_type("image/webp"),
            Ok("image/webp".to_string())
        );
        assert_eq!(
            sanitize_proxy_content_type(""),
            Ok("application/octet-stream".to_string())
        );
    }

    #[test]
    fn external_launch_uri_rejects_shell_injection_and_non_https() {
        assert!(validate_external_launch_uri("https://anilist.co/anime/21").is_ok());
        assert!(validate_external_launch_uri("mailto:support@example.com").is_ok());
        assert!(validate_external_launch_uri("http://example.com/").is_err());
        assert!(validate_external_launch_uri("javascript:alert(1)").is_err());
        assert!(validate_external_launch_uri("file:///etc/passwd").is_err());
        assert!(validate_external_launch_uri("https://127.0.0.1/admin").is_err());
        assert!(validate_external_launch_uri("https://example.com/?a=1&calc.exe").is_err());
        assert!(validate_external_launch_uri("https://example.com/|whoami").is_err());
        assert!(validate_external_launch_uri("https://example.com/\"test").is_err());
    }

    #[test]
    fn static_asset_handler_does_not_serve_spa_html_for_api_or_proxy() {
        let base = std::env::temp_dir().join(format!("zenkai_spa_guard_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("index.html"), "<html>spa</html>").unwrap();

        assert_eq!(
            serve_static_asset(&base, "/api/unknown").status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            serve_static_asset(&base, "/__proxy").status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            serve_static_asset(&base, "/watch/21").status(),
            StatusCode::OK
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn init_script_forwards_request_init_and_surfaces_api_errors() {
        let script = build_init_script(true);
        assert!(script.contains("method, headers, body"));
        assert!(script.contains("status: 502"));
        assert!(!script.contains("Fall through to network only if Rust route is not mapped"));
    }

    #[test]
    fn single_instance_lock_blocks_side_effectful_init_when_held() {
        let mut init_called = false;
        let blocked = run_after_single_instance_lock(
            true,
            || None,
            || {
                init_called = true;
                Ok(42)
            },
        )
        .unwrap();
        assert!(blocked.is_none());
        assert!(
            !init_called,
            "init must NOT run when single-instance lock is not acquired"
        );

        let mut isolated_called = false;
        let isolated = run_after_single_instance_lock(
            false,
            || panic!("lock must not be acquired when disabled"),
            || {
                isolated_called = true;
                Ok(7)
            },
        )
        .unwrap()
        .expect("isolated mode should run init");
        assert!(isolated_called);
        assert_eq!(isolated.1, 7);

        let sock =
            std::env::temp_dir().join(format!("zenkai_lock_order_{}.sock", std::process::id()));
        let first_guard = zenkai_core::os_hooks::acquire_single_instance_lock(sock.clone())
            .expect("first guard acquires lock");
        let mut second_init_called = false;
        let second = run_after_single_instance_lock(
            true,
            || zenkai_core::os_hooks::acquire_single_instance_lock(sock.clone()),
            || {
                second_init_called = true;
                Ok(())
            },
        )
        .unwrap();
        assert!(second.is_none());
        assert!(
            !second_init_called,
            "second instance must NOT initialize while first holds OS lock"
        );
        drop(first_guard);
    }
}
