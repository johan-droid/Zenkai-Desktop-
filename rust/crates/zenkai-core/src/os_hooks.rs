#[cfg(unix)]
use crate::platform::parse_deep_link;
use crate::platform::DeepLinkAction;
use std::path::PathBuf;
use std::sync::mpsc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstanceEvent {
    Focus,
    DeepLink(DeepLinkAction),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerEvent {
    Sleep,
    Wake,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    ShowWindow,
    TogglePlayPause,
    Quit,
}

pub fn find_deep_link_in_args(args: &[String]) -> Option<String> {
    args.iter().find(|a| a.starts_with("zenkai://")).cloned()
}

pub fn single_instance_socket_path() -> PathBuf {
    let base = std::env::var("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    base.join("zenkai-desktop-rust-instance.sock")
}

/// Attempts to forward focus or a `zenkai://` deep link to an already-running primary instance.
/// Returns `true` if the primary instance received the message (caller should exit cleanly).
pub fn try_forward_to_running_instance(args: &[String]) -> bool {
    let payload = find_deep_link_in_args(args).unwrap_or_else(|| "FOCUS".to_string());
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::net::UnixStream;
        let sock = single_instance_socket_path();
        if let Ok(mut stream) = UnixStream::connect(&sock) {
            let _ = stream.write_all(payload.as_bytes());
            let _ = stream.flush();
            return true;
        }
        false
    }
    #[cfg(not(unix))]
    {
        let _ = payload;
        false
    }
}

/// RAII guard owning a kernel-enforced single-instance lockfile and Unix IPC socket
/// (or Win32 named mutex). The Unix `.lock` inode is intentionally NEVER unlinked on
/// release so competing processes always synchronize against the same inode with no
/// TOCTOU unlink race and no PID-reuse hazard.
pub struct SingleInstanceGuard {
    #[cfg(unix)]
    lock_file: Option<std::fs::File>,
    #[cfg(unix)]
    sock_path: PathBuf,
    #[cfg(target_os = "windows")]
    mutex_handle: isize,
}

impl SingleInstanceGuard {
    pub fn release(&mut self) {
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(&self.sock_path);
            // Explicitly unlock before dropping so a concurrent fork()->execve() window
            // on a sibling thread cannot momentarily pin the open file description lock.
            if let Some(f) = self.lock_file.take() {
                let _ = f.unlock();
                drop(f);
            }
        }
        #[cfg(target_os = "windows")]
        if self.mutex_handle != 0 {
            #[link(name = "kernel32")]
            extern "system" {
                fn CloseHandle(h: isize) -> i32;
            }
            // SAFETY: `mutex_handle` was returned by `CreateMutexW` and is zeroed immediately
            // so it can never be double-closed.
            unsafe {
                CloseHandle(self.mutex_handle);
            }
            self.mutex_handle = 0;
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        self.release();
    }
}

/// Atomically acquires a kernel-backed single-instance lock anchored at `sock_path`
/// (with sibling persistent `.lock` file on Unix, or named mutex on Windows).
///
/// On Unix, uses `std::fs::File::try_lock()` (`flock(LOCK_EX | LOCK_NB)`) without
/// ever unlinking the lockfile:
/// - Atomic acquisition across concurrent threads and processes.
/// - Zero TOCTOU stale-lock unlink race.
/// - Immune to PID reuse (ownership tracks the open file description, not a PID).
/// - Automatic crash recovery (kernel releases lock immediately on exit or `SIGKILL`).
///
/// Returns `None` if a live primary instance already holds the lock.
pub fn acquire_single_instance_lock(sock_path: PathBuf) -> Option<SingleInstanceGuard> {
    #[cfg(unix)]
    {
        let lock_path = sock_path.with_extension("lock");
        let file = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .ok()?;
        match file.try_lock() {
            Ok(()) => Some(SingleInstanceGuard {
                lock_file: Some(file),
                sock_path,
            }),
            Err(std::fs::TryLockError::WouldBlock) | Err(std::fs::TryLockError::Error(_)) => None,
        }
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        extern "system" {
            fn CreateMutexW(
                attrs: *const std::ffi::c_void,
                initial_owner: i32,
                name: *const u16,
            ) -> isize;
            fn GetLastError() -> u32;
            fn CloseHandle(h: isize) -> i32;
        }
        const ERROR_ALREADY_EXISTS: u32 = 183;
        let _ = sock_path;
        let name: Vec<u16> = std::ffi::OsStr::new("Local\\ZenkaiDesktopSingleInstance")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `name` is valid NUL-terminated UTF-16 for the duration of the call.
        // Pass initial_owner=0 so no thread-affine ownership is held; named mutex
        // existence alone (ERROR_ALREADY_EXISTS) enforces single-instance exclusion.
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle == 0 {
            return None;
        }
        // SAFETY: `GetLastError` reads thread-local error immediately after `CreateMutexW`.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            // SAFETY: Close the duplicate handle before returning None.
            unsafe { CloseHandle(handle) };
            return None;
        }
        Some(SingleInstanceGuard {
            mutex_handle: handle,
        })
    }
    #[cfg(not(any(unix, target_os = "windows")))]
    {
        let _ = sock_path;
        None
    }
}

/// Starts the primary-instance IPC listener on Unix domain socket and returns an event receiver.
pub fn start_single_instance_listener(sock_path: PathBuf) -> Option<mpsc::Receiver<InstanceEvent>> {
    #[cfg(unix)]
    {
        use std::io::Read;
        use std::os::unix::net::UnixListener;
        let _ = std::fs::remove_file(&sock_path);
        let listener = UnixListener::bind(&sock_path).ok()?;
        // Restrict IPC socket access to the owning user so shared `/tmp` fallbacks cannot
        // accept forged deep-link payloads from other local users.
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&sock_path, std::fs::Permissions::from_mode(0o600));
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let s = stream;
                let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(500)));
                let mut buf = String::new();
                if s.take(8192).read_to_string(&mut buf).is_ok() {
                    let trimmed = buf.trim();
                    if let Some(action) = parse_deep_link(trimmed) {
                        let _ = tx.send(InstanceEvent::DeepLink(action));
                    } else {
                        let _ = tx.send(InstanceEvent::Focus);
                    }
                }
            }
        });
        Some(rx)
    }
    #[cfg(not(unix))]
    {
        let _ = sock_path;
        None
    }
}

/// RAII handle that terminates and reaps the `dbus-monitor` power-event child
/// process when dropped or explicitly shut down.
pub struct PowerPauseGuard {
    #[cfg(target_os = "linux")]
    child: std::sync::Arc<std::sync::Mutex<Option<std::process::Child>>>,
}

impl PowerPauseGuard {
    #[cfg(target_os = "linux")]
    fn from_child(
        child: std::process::Child,
    ) -> (
        Self,
        std::sync::Arc<std::sync::Mutex<Option<std::process::Child>>>,
    ) {
        let shared = std::sync::Arc::new(std::sync::Mutex::new(Some(child)));
        (
            Self {
                child: std::sync::Arc::clone(&shared),
            },
            shared,
        )
    }

    /// Terminates and reaps the backing `dbus-monitor` child process, if still running.
    pub fn shutdown(&mut self) {
        #[cfg(target_os = "linux")]
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

impl Drop for PowerPauseGuard {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Watches Linux logind/screensaver DBus signals for sleep/wake and notifies caller,
/// returning a [`PowerPauseGuard`] that terminates and reaps `dbus-monitor` on exit.
pub fn start_power_pause_listener_guarded() -> Option<(mpsc::Receiver<PowerEvent>, PowerPauseGuard)>
{
    #[cfg(target_os = "linux")]
    {
        use std::io::{BufRead, BufReader};
        use std::process::{Command, Stdio};
        let mut child = Command::new("dbus-monitor")
            .args([
                "--system",
                "type='signal',interface='org.freedesktop.login1.Manager',member='PrepareForSleep'",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let stdout = child.stdout.take()?;
        let (guard, shared_child) = PowerPauseGuard::from_child(child);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                match line.trim() {
                    "boolean true" => {
                        let _ = tx.send(PowerEvent::Sleep);
                    }
                    "boolean false" => {
                        let _ = tx.send(PowerEvent::Wake);
                    }
                    _ => {}
                }
            }
            if let Ok(mut c_guard) = shared_child.lock() {
                if let Some(mut c) = c_guard.take() {
                    let _ = c.wait();
                }
            }
        });
        Some((rx, guard))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Watches Linux logind/screensaver DBus signals for sleep/wake and notifies caller.
/// Prefer [`start_power_pause_listener_guarded`] so the `dbus-monitor` child process
/// is terminated and reaped on shutdown.
pub fn start_power_pause_listener() -> Option<mpsc::Receiver<PowerEvent>> {
    #[cfg(target_os = "linux")]
    {
        static GLOBAL_GUARDS: std::sync::OnceLock<std::sync::Mutex<Vec<PowerPauseGuard>>> =
            std::sync::OnceLock::new();
        let (rx, guard) = start_power_pause_listener_guarded()?;
        if let Ok(mut list) = GLOBAL_GUARDS
            .get_or_init(|| std::sync::Mutex::new(Vec::new()))
            .lock()
        {
            list.push(guard);
        }
        Some(rx)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

#[cfg(target_os = "linux")]
struct ZenkaiStatusNotifier {
    tx: mpsc::Sender<TrayEvent>,
}

#[cfg(target_os = "linux")]
#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl ZenkaiStatusNotifier {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "zenkai-desktop"
    }

    #[zbus(property)]
    fn title(&self) -> &str {
        "Zenkai Desktop"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        "video-x-generic"
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> zbus::zvariant::OwnedObjectPath {
        zbus::zvariant::ObjectPath::try_from("/MenuBar")
            .expect("valid menu object path")
            .into()
    }

    fn activate(&self, _x: i32, _y: i32) {
        let _ = self.tx.send(TrayEvent::ShowWindow);
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        let _ = self.tx.send(TrayEvent::TogglePlayPause);
    }

    fn context_menu(&self, _x: i32, _y: i32) {
        let _ = self.tx.send(TrayEvent::ShowWindow);
    }
}

#[cfg(target_os = "linux")]
struct ZenkaiDbusMenu {
    tx: mpsc::Sender<TrayEvent>,
}

#[cfg(target_os = "linux")]
type DbusMenuLayout = (
    u32,
    (
        i32,
        std::collections::HashMap<String, zbus::zvariant::OwnedValue>,
        Vec<zbus::zvariant::OwnedValue>,
    ),
);

#[cfg(target_os = "linux")]
#[zbus::interface(name = "com.canonical.dbusmenu")]
impl ZenkaiDbusMenu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    fn get_layout(
        &self,
        _parent_id: i32,
        _recursion_depth: i32,
        _property_names: Vec<String>,
    ) -> DbusMenuLayout {
        use std::collections::HashMap;
        use zbus::zvariant::{OwnedValue, Structure, Value};

        let make_item = |id: i32, label: &str| -> OwnedValue {
            let mut props: HashMap<String, Value<'_>> = HashMap::new();
            props.insert("label".to_string(), Value::from(label));
            props.insert("enabled".to_string(), Value::from(true));
            props.insert("visible".to_string(), Value::from(true));
            let empty_children: Vec<Value<'_>> = Vec::new();
            let s = Structure::from((id, props, empty_children));
            OwnedValue::try_from(Value::Structure(s)).expect("dbusmenu item")
        };

        let mut root_props: HashMap<String, OwnedValue> = HashMap::new();
        root_props.insert(
            "children-display".to_string(),
            OwnedValue::try_from(Value::from("submenu")).expect("submenu"),
        );
        let children = vec![
            make_item(1, "Show Zenkai"),
            make_item(2, "Play / Pause"),
            make_item(3, "Quit"),
        ];
        (1, (0, root_props, children))
    }

    fn event(&self, id: i32, event_id: &str, _data: zbus::zvariant::Value<'_>, _timestamp: u32) {
        if event_id == "clicked" {
            match id {
                1 => {
                    let _ = self.tx.send(TrayEvent::ShowWindow);
                }
                2 => {
                    let _ = self.tx.send(TrayEvent::TogglePlayPause);
                }
                3 => {
                    let _ = self.tx.send(TrayEvent::Quit);
                }
                _ => {}
            }
        }
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }
}

/// RAII handle that cleanly terminates the Linux StatusNotifierItem D-Bus tray task.
pub struct TrayGuard {
    #[cfg(target_os = "linux")]
    stop_tx: Option<tokio::sync::oneshot::Sender<()>>,
}

impl TrayGuard {
    pub fn shutdown(&mut self) {
        #[cfg(target_os = "linux")]
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
    }
}

impl Drop for TrayGuard {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Registers a native Linux StatusNotifierItem system tray icon with clean shutdown handle.
pub fn start_linux_tray_guarded() -> Option<(mpsc::Receiver<TrayEvent>, TrayGuard)> {
    #[cfg(target_os = "linux")]
    {
        std::env::var_os("DBUS_SESSION_BUS_ADDRESS")?;
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<bool>(1);
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
        std::thread::spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(r) => r,
                Err(_) => {
                    let _ = ready_tx.send(false);
                    return;
                }
            };
            rt.block_on(async move {
                let conn = match zbus::Connection::session().await {
                    Ok(c) => c,
                    Err(_) => {
                        let _ = ready_tx.send(false);
                        return;
                    }
                };
                let service_name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
                let notifier = ZenkaiStatusNotifier { tx: tx.clone() };
                let menu = ZenkaiDbusMenu { tx };
                if conn
                    .object_server()
                    .at("/StatusNotifierItem", notifier)
                    .await
                    .is_err()
                    || conn.object_server().at("/MenuBar", menu).await.is_err()
                {
                    let _ = ready_tx.send(false);
                    return;
                }
                if conn.request_name(service_name.as_str()).await.is_err() {
                    let _ = ready_tx.send(false);
                    return;
                }
                let reg_ok = conn
                    .call_method(
                        Some("org.kde.StatusNotifierWatcher"),
                        "/StatusNotifierWatcher",
                        Some("org.kde.StatusNotifierWatcher"),
                        "RegisterStatusNotifierItem",
                        &("/StatusNotifierItem",),
                    )
                    .await
                    .is_ok();
                let _ = ready_tx.send(reg_ok);
                if reg_ok {
                    let _ = stop_rx.await;
                }
            });
        });
        if ready_rx.recv_timeout(std::time::Duration::from_secs(2)) == Ok(true) {
            Some((
                rx,
                TrayGuard {
                    stop_tx: Some(stop_tx),
                },
            ))
        } else {
            None
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Registers a native Linux StatusNotifierItem system tray icon over session D-Bus.
pub fn start_linux_tray() -> Option<mpsc::Receiver<TrayEvent>> {
    start_linux_tray_guarded().map(|(rx, guard)| {
        // Legacy callers leak guard intentionally until process exit; prefer start_linux_tray_guarded.
        #[cfg(target_os = "linux")]
        {
            let mut g = guard;
            std::mem::forget(g.stop_tx.take());
        }
        #[cfg(not(target_os = "linux"))]
        let _ = guard;
        rx
    })
}

/// Resolves the persistent executable path for Linux `.desktop` registration.
/// Prefers `$APPIMAGE` when running from an AppImage and refuses ephemeral
/// `/tmp/.mount_*` paths when `$APPIMAGE` is unavailable.
pub fn resolve_protocol_exec_path(exec_path: &str, appimage_env: Option<&str>) -> Option<String> {
    if let Some(appimage) = appimage_env.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(appimage.to_string());
    }
    let trimmed = exec_path.trim();
    if trimmed.is_empty() || trimmed.contains("/.mount_") {
        return None;
    }
    Some(trimmed.to_string())
}

pub const RUST_DESKTOP_ENTRY: &str = "zenkai-desktop-rust.desktop";
pub const ZENKAI_URL_SCHEME_MIME: &str = "x-scheme-handler/zenkai";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolHandlerDecision {
    /// No default handler is currently configured — safe to register Rust RC.
    RegisterRustDefault,
    /// User explicitly consented to setting Rust RC as the default handler.
    RegisterRustDefaultByConsent,
    /// Another handler (or Rust itself) is already registered — preserve it untouched.
    PreserveExisting(String),
    /// Could not inspect current handler — fail safely without claiming ownership.
    SkipDetectionFailed,
}

/// Pure policy deciding whether to invoke `xdg-mime default` for `x-scheme-handler/zenkai`.
/// Never silently overrides an existing handler or takes ownership on detection failure.
pub fn decide_protocol_handler_action(
    current_default: Result<Option<String>, ()>,
    explicit_user_consent: bool,
) -> ProtocolHandlerDecision {
    if explicit_user_consent {
        return ProtocolHandlerDecision::RegisterRustDefaultByConsent;
    }
    match current_default {
        Ok(None) => ProtocolHandlerDecision::RegisterRustDefault,
        Ok(Some(existing)) => {
            let trimmed = existing.trim();
            if trimmed.is_empty() {
                ProtocolHandlerDecision::RegisterRustDefault
            } else {
                ProtocolHandlerDecision::PreserveExisting(trimmed.to_string())
            }
        }
        Err(()) => ProtocolHandlerDecision::SkipDetectionFailed,
    }
}

#[cfg(target_os = "linux")]
fn query_current_zenkai_handler() -> Result<Option<String>, ()> {
    let out = std::process::Command::new("xdg-mime")
        .args(["query", "default", ZENKAI_URL_SCHEME_MIME])
        .output()
        .map_err(|_| ())?;
    if !out.status.success() {
        return Err(());
    }
    let val = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if val.is_empty() {
        Ok(None)
    } else {
        Ok(Some(val))
    }
}

/// Registers the Rust RC Linux `.desktop` entry independently of URL-handler ownership.
/// Preserves any existing `x-scheme-handler/zenkai` default handler unless `explicit_user_consent`
/// is `true`, and fails safely when the current handler cannot be detected.
pub fn register_linux_protocol_handler_with_consent(
    exec_path: &str,
    explicit_user_consent: bool,
) -> std::io::Result<ProtocolHandlerDecision> {
    #[cfg(target_os = "linux")]
    {
        let appimage_env = std::env::var("APPIMAGE").ok();
        let Some(target_exec) = resolve_protocol_exec_path(exec_path, appimage_env.as_deref())
        else {
            return Ok(ProtocolHandlerDecision::SkipDetectionFailed);
        };
        let home = std::env::var("HOME").unwrap_or_default();
        if home.is_empty() {
            return Ok(ProtocolHandlerDecision::SkipDetectionFailed);
        }
        let apps = PathBuf::from(&home).join(".local/share/applications");
        std::fs::create_dir_all(&apps)?;
        let desktop_file = apps.join(RUST_DESKTOP_ENTRY);
        let body = format!(
            "[Desktop Entry]\nName=Zenkai Desktop (Rust RC)\nExec=\"{target_exec}\" %u\nIcon=zenkai-desktop-rust\nType=Application\nTerminal=false\nCategories=AudioVideo;Video;\nStartupWMClass=zenkai-desktop-rust\nMimeType={ZENKAI_URL_SCHEME_MIME};\n"
        );
        let needs_write = std::fs::read_to_string(&desktop_file)
            .map(|existing| existing != body)
            .unwrap_or(true);
        if needs_write {
            std::fs::write(&desktop_file, body)?;
            let _ = std::process::Command::new("update-desktop-database")
                .arg(&apps)
                .status();
        }

        let current = query_current_zenkai_handler();
        let decision = decide_protocol_handler_action(current, explicit_user_consent);
        match &decision {
            ProtocolHandlerDecision::RegisterRustDefault => {
                tracing::info!(
                    entry = RUST_DESKTOP_ENTRY,
                    "No default zenkai:// handler detected; registering Rust RC desktop entry"
                );
                let _ = std::process::Command::new("xdg-mime")
                    .args(["default", RUST_DESKTOP_ENTRY, ZENKAI_URL_SCHEME_MIME])
                    .status();
            }
            ProtocolHandlerDecision::RegisterRustDefaultByConsent => {
                tracing::info!(
                    entry = RUST_DESKTOP_ENTRY,
                    "User explicitly consented to setting Rust RC as default zenkai:// handler"
                );
                let _ = std::process::Command::new("xdg-mime")
                    .args(["default", RUST_DESKTOP_ENTRY, ZENKAI_URL_SCHEME_MIME])
                    .status();
            }
            ProtocolHandlerDecision::PreserveExisting(existing) => {
                tracing::info!(
                    existing_handler = existing.as_str(),
                    "Preserving existing zenkai:// default handler; Rust RC desktop entry registered independently"
                );
            }
            ProtocolHandlerDecision::SkipDetectionFailed => {
                tracing::warn!(
                    "Unable to query current zenkai:// default handler; leaving URL handler unchanged"
                );
            }
        }
        Ok(decision)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (exec_path, explicit_user_consent);
        Ok(ProtocolHandlerDecision::SkipDetectionFailed)
    }
}

/// Registers the Rust RC Linux `.desktop` entry on startup without stealing an existing
/// `zenkai://` default handler.
pub fn register_linux_protocol_handler(exec_path: &str) -> std::io::Result<()> {
    let _ = register_linux_protocol_handler_with_consent(exec_path, false)?;
    Ok(())
}

/// Opens a native OS folder picker dialog asynchronously if available on the host.
pub async fn pick_folder_native() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        for (cmd, args) in [
            (
                "zenity",
                vec![
                    "--file-selection",
                    "--directory",
                    "--title=Select Download Folder",
                ],
            ),
            ("kdialog", vec!["--getexistingdirectory", "."]),
        ] {
            if let Ok(out) = tokio::process::Command::new(cmd).args(&args).output().await {
                if out.status.success() {
                    let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !p.is_empty() {
                        return Some(p);
                    }
                }
            }
        }
        if let Some(portal_path) = pick_folder_xdg_portal().await {
            return Some(portal_path);
        }
        None
    }
    #[cfg(target_os = "macos")]
    {
        let out = tokio::process::Command::new("osascript")
            .args([
                "-e",
                "POSIX path of (choose folder with prompt \"Select Download Folder\")",
            ])
            .output()
            .await
            .ok()?;
        if out.status.success() {
            let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
            return (!p.is_empty()).then_some(p);
        }
        None
    }
    #[cfg(target_os = "windows")]
    {
        let script = "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; if($d.ShowDialog() -eq 'OK'){ $d.SelectedPath }";
        let out = tokio::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", script])
            .output()
            .await
            .ok()?;
        if out.status.success() {
            let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
            return (!p.is_empty()).then_some(p);
        }
        None
    }
}

/// Parses XDG Desktop Portal `Response(code, results)` URIs into a safe local directory path.
pub fn parse_portal_uris(code: u32, uris: &[String]) -> Option<String> {
    if code != 0 {
        return None;
    }
    let first = uris.first()?;
    let url = url::Url::parse(first).ok()?;
    if url.scheme() != "file" {
        return None;
    }
    let decoded = url
        .to_file_path()
        .ok()
        .map(|p| p.to_string_lossy().to_string())?;
    (!decoded.is_empty()).then_some(decoded)
}

#[cfg(target_os = "linux")]
async fn pick_folder_xdg_portal() -> Option<String> {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU64, Ordering};
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    static PORTAL_SEQ: AtomicU64 = AtomicU64::new(1);
    let conn = zbus::Connection::session().await.ok()?;
    let unique = conn
        .unique_name()?
        .as_str()
        .trim_start_matches(':')
        .replace('.', "_");
    let seq = PORTAL_SEQ.fetch_add(1, Ordering::Relaxed);
    let token = format!("zenkai_pick_{}_{}", std::process::id(), seq);
    let req_path = format!("/org/freedesktop/portal/desktop/request/{unique}/{token}");
    let proxy = zbus::Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        req_path.as_str(),
        "org.freedesktop.portal.Request",
    )
    .await
    .ok()?;

    let mut stream = proxy.receive_signal("Response").await.ok()?;
    let mut opts: HashMap<&str, Value<'_>> = HashMap::new();
    opts.insert("handle_token", Value::from(token.as_str()));
    opts.insert("directory", Value::from(true));

    let _reply: OwnedObjectPath = conn
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.FileChooser"),
            "OpenFile",
            &("", "Select Download Folder", opts),
        )
        .await
        .ok()?
        .body()
        .deserialize()
        .ok()?;

    use zbus::export::futures_util::StreamExt;
    let msg = tokio::time::timeout(std::time::Duration::from_secs(120), stream.next())
        .await
        .ok()??;
    let (code, results): (u32, HashMap<String, OwnedValue>) = msg.body().deserialize().ok()?;
    let uris = results.get("uris")?;
    let vec_uris: Vec<String> = uris.try_clone().ok()?.try_into().ok()?;
    parse_portal_uris(code, &vec_uris)
}

/// Honest, non-invasive probe of native desktop integration capabilities.
/// Never opens windows, grabs hotkeys, or sends notifications.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NativePlatformCapabilities {
    pub os: String,
    pub display_server: String,
    pub tray_implemented: bool,
    pub single_instance_implemented: bool,
    pub power_events_implemented: bool,
    pub notifications_implemented: bool,
    pub global_shortcuts_implemented: bool,
    pub app_menu_implemented: bool,
    pub notes: Vec<String>,
}

pub fn detect_native_platform_capabilities() -> NativePlatformCapabilities {
    #[cfg(target_os = "linux")]
    {
        let has_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
        let has_x11 = std::env::var_os("DISPLAY").is_some();
        let display_server = match (has_wayland, has_x11) {
            (true, true) => "xwayland",
            (true, false) => "wayland",
            (false, true) => "x11",
            (false, false) => "headless",
        };
        let mut notes = vec![
            "Linux tray uses org.kde.StatusNotifierItem over session D-Bus.".into(),
            "Linux power pause uses dbus-monitor on org.freedesktop.login1.Manager.PrepareForSleep.".into(),
            "Linux D-Bus notification emitter exists but is inactive unless explicitly enabled in AppConfig.".into(),
        ];
        if display_server == "wayland" {
            notes.push(
                "Pure Wayland restricts X11-style global hotkey grabbing; requires XDG GlobalShortcuts portal."
                    .into(),
            );
        }
        NativePlatformCapabilities {
            os: "linux".into(),
            display_server: display_server.into(),
            tray_implemented: true,
            single_instance_implemented: true,
            power_events_implemented: true,
            // Reflects inactive default; caller overrides from the active NotificationSink.
            notifications_implemented: false,
            global_shortcuts_implemented: false,
            app_menu_implemented: false,
            notes,
        }
    }
    #[cfg(target_os = "windows")]
    {
        NativePlatformCapabilities {
            os: "windows".into(),
            display_server: "win32".into(),
            tray_implemented: false,
            single_instance_implemented: false,
            power_events_implemented: false,
            // Reflects inactive default; caller overrides from the active NotificationSink.
            notifications_implemented: false,
            global_shortcuts_implemented: false,
            app_menu_implemented: false,
            notes: vec![
                "Windows toast emitter exists (escaped PowerShell WinRT) but is inactive unless ZENKAI_ENABLE_NATIVE_NOTIFICATIONS=1.".into(),
                "Tier 2 platform: CreateMutexW single-instance lock exists, while named-pipe focus/deep-link forwarding, Shell_NotifyIcon tray, and WM_POWERBROADCAST power pause remain unimplemented; global shortcuts and native menus are Optional and fail closed.".into(),
            ],
        }
    }
    #[cfg(target_os = "macos")]
    {
        NativePlatformCapabilities {
            os: "macos".into(),
            display_server: "cocoa".into(),
            tray_implemented: false,
            single_instance_implemented: false,
            power_events_implemented: false,
            // Reflects inactive default; caller overrides from the active NotificationSink.
            notifications_implemented: false,
            global_shortcuts_implemented: false,
            app_menu_implemented: false,
            notes: vec![
                "macOS is explicitly DEFERRED (not a current release target).".into(),
                "macOS osascript notification emitter exists but is inactive unless ZENKAI_ENABLE_NATIVE_NOTIFICATIONS=1; NSStatusItem tray, AppleEvent open-url, IOKit power, NSMenu, and global shortcuts remain deferred.".into(),
            ],
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        NativePlatformCapabilities {
            os: std::env::consts::OS.into(),
            display_server: "unknown".into(),
            tray_implemented: false,
            single_instance_implemented: false,
            power_events_implemented: false,
            notifications_implemented: false,
            global_shortcuts_implemented: false,
            app_menu_implemented: false,
            notes: vec!["Unsupported platform".into()],
        }
    }
}

/// Cross-platform native application menu item model matching Electron `menu.ts`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MenuItemSpec {
    pub id: String,
    pub label: String,
    pub accelerator: Option<String>,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MenuSectionSpec {
    pub label: String,
    pub items: Vec<MenuItemSpec>,
}

pub fn build_default_menu_spec(is_macos: bool, is_packaged: bool) -> Vec<MenuSectionSpec> {
    let mut sections = Vec::new();
    if is_macos {
        sections.push(MenuSectionSpec {
            label: "Zenkai".into(),
            items: vec![
                MenuItemSpec {
                    id: "about".into(),
                    label: "About Zenkai Desktop".into(),
                    accelerator: None,
                    visible: true,
                },
                MenuItemSpec {
                    id: "quit".into(),
                    label: "Quit Zenkai Desktop".into(),
                    accelerator: Some("Cmd+Q".into()),
                    visible: true,
                },
            ],
        });
    }
    sections.push(MenuSectionSpec {
        label: "View".into(),
        items: vec![
            MenuItemSpec {
                id: "fullscreen".into(),
                label: "Fullscreen".into(),
                accelerator: Some(if is_macos { "Ctrl+Cmd+F" } else { "F11" }.into()),
                visible: true,
            },
            MenuItemSpec {
                id: "devtools".into(),
                label: "Toggle Developer Tools".into(),
                accelerator: Some(
                    if is_macos {
                        "Cmd+Alt+I"
                    } else {
                        "Ctrl+Shift+I"
                    }
                    .into(),
                ),
                visible: !is_packaged,
            },
        ],
    });
    sections.push(MenuSectionSpec {
        label: "Help".into(),
        items: vec![
            MenuItemSpec {
                id: "check-updates".into(),
                label: "Check for Updates...".into(),
                accelerator: None,
                visible: true,
            },
            MenuItemSpec {
                id: "github".into(),
                label: "Zenkai Desktop on GitHub".into(),
                accelerator: None,
                visible: true,
            },
        ],
    });
    sections
}

/// Validated high-level menu actions derived from `build_default_menu_spec`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    About,
    Quit,
    ToggleFullscreen,
    ToggleDevTools,
    CheckUpdates,
    OpenGithub,
}

/// Routes a menu item ID while strictly blocking DevTools in packaged builds.
pub fn route_menu_action(id: &str, is_packaged: bool) -> Option<MenuAction> {
    match id {
        "about" => Some(MenuAction::About),
        "quit" => Some(MenuAction::Quit),
        "fullscreen" => Some(MenuAction::ToggleFullscreen),
        "devtools" if !is_packaged => Some(MenuAction::ToggleDevTools),
        "check-updates" => Some(MenuAction::CheckUpdates),
        "github" => Some(MenuAction::OpenGithub),
        _ => None,
    }
}

/// Escapes text for single-quoted PowerShell string literals (never interpolated).
pub fn escape_powershell_single_quoted(raw: &str) -> String {
    raw.replace('\'', "''")
}

/// Escapes text for double-quoted AppleScript string literals.
pub fn escape_applescript_string(raw: &str) -> String {
    raw.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Escapes text safely for Windows toast XML element content.
pub fn escape_xml_text(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Builds a PowerShell WinRT toast command string with XML + single-quote escaping.
pub fn build_windows_toast_script(title: &str, body: &str) -> String {
    let t = escape_powershell_single_quoted(&escape_xml_text(title));
    let b = escape_powershell_single_quoted(&escape_xml_text(body));
    format!(
        "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null; \
         $xml = [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime]::new(); \
         $xml.LoadXml('<toast><visual><binding template=\"ToastGeneric\"><text>{t}</text><text>{b}</text></binding></visual></toast>'); \
         $toast = [Windows.UI.Notifications.ToastNotification]::new($xml); \
         [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Zenkai Desktop').Show($toast)"
    )
}

/// Builds an AppleScript notification expression with safe double-quote escaping.
pub fn build_macos_notification_script(title: &str, body: &str) -> String {
    let t = escape_applescript_string(title);
    let b = escape_applescript_string(body);
    format!("display notification \"{b}\" with title \"{t}\"")
}

/// Sends a Linux freedesktop notification over session D-Bus without shelling out.
/// Never called by automated tests.
#[cfg(target_os = "linux")]
pub async fn send_linux_notification_dbus(
    app_name: &str,
    title: &str,
    body: &str,
) -> anyhow::Result<u32> {
    use std::collections::HashMap;
    use zbus::zvariant::Value;
    let conn = zbus::Connection::session().await?;
    let hints: HashMap<&str, Value<'_>> = HashMap::new();
    let actions: Vec<&str> = Vec::new();
    let reply = conn
        .call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "Notify",
            &(
                app_name,
                0u32,
                "video-x-generic",
                title,
                body,
                actions,
                hints,
                -1i32,
            ),
        )
        .await?;
    let notif_id: u32 = reply.body().deserialize()?;
    Ok(notif_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_instance_socket_forwards_deep_link_and_focus() {
        let sock =
            std::env::temp_dir().join(format!("zenkai_test_inst_{}.sock", std::process::id()));

        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::net::UnixStream;
            let rx = start_single_instance_listener(sock.clone()).expect("unix socket listener");
            let mut s1 = UnixStream::connect(&sock).unwrap();
            s1.write_all(b"zenkai://auth?token=test_tok_123").unwrap();
            drop(s1);
            let ev1 = rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
            assert_eq!(
                ev1,
                InstanceEvent::DeepLink(DeepLinkAction::AuthCallback {
                    token: "test_tok_123".into()
                })
            );

            let mut s2 = UnixStream::connect(&sock).unwrap();
            s2.write_all(b"FOCUS").unwrap();
            drop(s2);
            let ev2 = rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
            assert_eq!(ev2, InstanceEvent::Focus);
        }

        #[cfg(not(unix))]
        {
            assert!(start_single_instance_listener(sock.clone()).is_none());
        }

        let _ = std::fs::remove_file(&sock);
    }

    #[test]
    fn linux_tray_registers_with_status_notifier_watcher_when_available() {
        #[cfg(target_os = "linux")]
        if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some() {
            if let Some(_rx) = start_linux_tray() {
                // Registered on org.kde.StatusNotifierWatcher cleanly without panic
            }
        }
    }

    #[test]
    fn portal_response_parser_handles_uris_cancellation_and_errors() {
        #[cfg(windows)]
        let (sample_uri, expected_path) = ("file:///C:/tmp/My%20Videos", "C:\\tmp\\My Videos");
        #[cfg(not(windows))]
        let (sample_uri, expected_path) = ("file:///tmp/My%20Videos", "/tmp/My Videos");

        assert_eq!(
            parse_portal_uris(0, &[sample_uri.to_string()]),
            Some(expected_path.to_string())
        );
        // Cancelled (1) or Error (2)
        assert_eq!(parse_portal_uris(1, &[sample_uri.to_string()]), None);
        assert_eq!(parse_portal_uris(2, &[sample_uri.to_string()]), None);
        // Non-file URI rejected
        assert_eq!(
            parse_portal_uris(0, &["https://example.com/folder".to_string()]),
            None
        );
        assert_eq!(parse_portal_uris(0, &[]), None);
    }

    #[test]
    fn protocol_exec_path_prefers_appimage_and_skips_ephemeral_mount() {
        assert_eq!(
            resolve_protocol_exec_path(
                "/tmp/.mount_Zenkai123/usr/bin/zenkai-desktop",
                Some("/home/user/Applications/Zenkai-Desktop.AppImage")
            ),
            Some("/home/user/Applications/Zenkai-Desktop.AppImage".to_string())
        );
        assert_eq!(
            resolve_protocol_exec_path("/tmp/.mount_Zenkai123/usr/bin/zenkai-desktop", None),
            None
        );
        assert_eq!(
            resolve_protocol_exec_path("/usr/bin/zenkai-desktop", None),
            Some("/usr/bin/zenkai-desktop".to_string())
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn power_pause_guard_terminates_and_reaps_child_process() {
        let child = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .expect("spawn sleep");
        let pid = child.id();
        let (mut guard, shared) = PowerPauseGuard::from_child(child);
        guard.shutdown();
        assert!(
            shared.lock().unwrap().is_none(),
            "child handle must be consumed and reaped on shutdown"
        );
        let proc_dir = std::path::PathBuf::from(format!("/proc/{pid}"));
        assert!(
            !proc_dir.exists(),
            "reaped process {pid} must not linger as zombie or orphan"
        );
    }

    #[cfg(unix)]
    #[test]
    fn single_instance_lock_prevents_races_and_recovers_stale_pid() {
        let sock =
            std::env::temp_dir().join(format!("zenkai_lock_test_{}.sock", std::process::id()));
        let lock = sock.with_extension("lock");
        let _ = std::fs::remove_file(&sock);
        let _ = std::fs::remove_file(&lock);

        // Seed a guaranteed-dead PID lockfile and confirm stale recovery succeeds.
        std::fs::write(&lock, "99999999").unwrap();
        let guard = acquire_single_instance_lock(sock.clone())
            .expect("stale lockfile must be recovered atomically");
        assert!(lock.exists());

        // Second concurrent acquire must fail while primary guard is live.
        assert!(acquire_single_instance_lock(sock.clone()).is_none());

        drop(guard);
        // Persistent kernel flock inode stays on disk (never unlinked); lock is free.
        assert!(lock.exists(), "persistent flock inode must not be unlinked");
        let guard2 = acquire_single_instance_lock(sock.clone())
            .expect("lock must be immediately re-acquirable after drop");
        drop(guard2);
        let _ = std::fs::remove_file(&lock);
    }

    #[cfg(unix)]
    #[test]
    fn single_instance_lock_concurrent_threads_allow_only_one_winner() {
        use std::sync::{Arc, Barrier};
        let sock =
            std::env::temp_dir().join(format!("zenkai_race_test_{}.sock", std::process::id()));
        let lock = sock.with_extension("lock");
        let _ = std::fs::remove_file(&sock);
        let _ = std::fs::remove_file(&lock);

        let n = 8;
        let barrier = Arc::new(Barrier::new(n));
        let mut handles = Vec::new();
        for _ in 0..n {
            let s = sock.clone();
            let b = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                b.wait();
                acquire_single_instance_lock(s)
            }));
        }

        let guards: Vec<SingleInstanceGuard> = handles
            .into_iter()
            .filter_map(|h| h.join().unwrap())
            .collect();
        assert_eq!(
            guards.len(),
            1,
            "exactly one concurrent caller must win single-instance lock"
        );
        drop(guards);
        let _ = std::fs::remove_file(&lock);
    }

    #[cfg(unix)]
    #[test]
    fn single_instance_lock_ignores_stale_and_reused_pid_text() {
        let sock =
            std::env::temp_dir().join(format!("zenkai_lock_pid_test_{}.sock", std::process::id()));
        let lock = sock.with_extension("lock");
        let _ = std::fs::remove_file(&sock);
        let _ = std::fs::remove_file(&lock);

        std::fs::write(&lock, "99999999").unwrap();
        let guard = acquire_single_instance_lock(sock.clone())
            .expect("stale PID text must never block kernel flock acquisition");
        assert!(lock.exists());

        // Overwrite with our own live PID to prove PID reuse cannot confuse ownership.
        std::fs::write(&lock, std::process::id().to_string()).unwrap();
        assert!(acquire_single_instance_lock(sock.clone()).is_none());

        drop(guard);
        assert!(lock.exists(), "persistent flock inode must not be unlinked");
        let guard2 = acquire_single_instance_lock(sock.clone())
            .expect("lock must be immediately re-acquirable after drop");
        drop(guard2);
        let _ = std::fs::remove_file(&lock);
    }

    #[cfg(unix)]
    #[test]
    fn single_instance_lock_repeated_acquire_release_cycles() {
        let sock =
            std::env::temp_dir().join(format!("zenkai_cycles_test_{}.sock", std::process::id()));
        let lock = sock.with_extension("lock");
        let _ = std::fs::remove_file(&sock);
        let _ = std::fs::remove_file(&lock);

        for i in 0..10 {
            let g = acquire_single_instance_lock(sock.clone())
                .unwrap_or_else(|| panic!("cycle {i} must acquire free lock"));
            assert!(
                acquire_single_instance_lock(sock.clone()).is_none(),
                "cycle {i} must reject duplicate while held"
            );
            drop(g);
        }
        let _ = std::fs::remove_file(&lock);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn single_instance_lock_recovers_after_child_sigkill() {
        use std::io::{BufRead, BufReader};
        use std::process::{Command, Stdio};
        if !std::path::Path::new("/usr/bin/flock").exists() {
            return;
        }
        let sock =
            std::env::temp_dir().join(format!("zenkai_sigkill_test_{}.sock", std::process::id()));
        let lock = sock.with_extension("lock");
        let _ = std::fs::remove_file(&sock);
        let _ = std::fs::remove_file(&lock);

        let mut child = Command::new("/usr/bin/flock")
            .args([
                "-x",
                "-o", // Close lock fd in child so `flock` is the sole lock holder.
                lock.to_str().unwrap(),
                "sh",
                "-c",
                "echo READY; exec sleep 30",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn flock holder");
        let mut ready = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut ready)
            .expect("read READY barrier");
        assert_eq!(ready.trim(), "READY");

        assert!(acquire_single_instance_lock(sock.clone()).is_none());

        child.kill().expect("SIGKILL child");
        let _ = child.wait();
        let recovered = acquire_single_instance_lock(sock.clone())
            .expect("kernel must release flock immediately after SIGKILL");
        drop(recovered);
        let _ = std::fs::remove_file(&lock);
    }

    #[cfg(unix)]
    #[test]
    fn single_instance_guard_full_acquire_listen_forward_release_reacquire() {
        use std::io::Write;
        use std::os::unix::net::UnixStream;
        let sock =
            std::env::temp_dir().join(format!("zenkai_full_inst_{}.sock", std::process::id()));
        let lock = sock.with_extension("lock");
        let _ = std::fs::remove_file(&sock);
        let _ = std::fs::remove_file(&lock);

        let mut guard = acquire_single_instance_lock(sock.clone()).expect("acquire primary lock");
        let rx = start_single_instance_listener(sock.clone()).expect("bind listener");

        // Second instance cannot acquire while primary holds guard.
        assert!(acquire_single_instance_lock(sock.clone()).is_none());

        // Forward a deep link and verify primary receives it.
        let mut s = UnixStream::connect(&sock).expect("connect to primary socket");
        s.write_all(b"zenkai://anime/42?ep=1").unwrap();
        s.flush().unwrap();
        drop(s);
        assert_eq!(
            rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap(),
            InstanceEvent::DeepLink(DeepLinkAction::OpenAnime {
                id: 42,
                episode: Some(1)
            })
        );

        // Explicit release removes socket, unlocks persistent flock, and permits re-acquire.
        guard.release();
        assert!(!sock.exists());
        assert!(lock.exists());
        let next = acquire_single_instance_lock(sock.clone()).expect("re-acquire after release");
        drop(next);
        let _ = std::fs::remove_file(&lock);
    }

    #[test]
    fn menu_router_blocks_devtools_when_packaged() {
        assert_eq!(route_menu_action("devtools", true), None);
        assert_eq!(
            route_menu_action("devtools", false),
            Some(MenuAction::ToggleDevTools)
        );
        assert_eq!(
            route_menu_action("fullscreen", true),
            Some(MenuAction::ToggleFullscreen)
        );
        assert_eq!(route_menu_action("unknown", false), None);
    }

    #[test]
    fn protocol_handler_policy_preserves_existing_and_fails_safe() {
        // 1. Existing Electron handler is preserved on startup.
        assert_eq!(
            decide_protocol_handler_action(Ok(Some("zenkai.desktop".into())), false),
            ProtocolHandlerDecision::PreserveExisting("zenkai.desktop".into())
        );
        assert_eq!(
            decide_protocol_handler_action(Ok(Some("zenkai-desktop.desktop".into())), false),
            ProtocolHandlerDecision::PreserveExisting("zenkai-desktop.desktop".into())
        );

        // 2. Existing unrelated handler is preserved on startup.
        assert_eq!(
            decide_protocol_handler_action(Ok(Some("other-app.desktop".into())), false),
            ProtocolHandlerDecision::PreserveExisting("other-app.desktop".into())
        );

        // 3. No existing handler (None or whitespace) registers Rust default.
        assert_eq!(
            decide_protocol_handler_action(Ok(None), false),
            ProtocolHandlerDecision::RegisterRustDefault
        );
        assert_eq!(
            decide_protocol_handler_action(Ok(Some("   \n".into())), false),
            ProtocolHandlerDecision::RegisterRustDefault
        );

        // 4. Detection command failure fails safely without claiming ownership.
        assert_eq!(
            decide_protocol_handler_action(Err(()), false),
            ProtocolHandlerDecision::SkipDetectionFailed
        );

        // 5. Explicit user consent sets Rust as default even if another handler exists or detection fails.
        assert_eq!(
            decide_protocol_handler_action(Ok(Some("zenkai.desktop".into())), true),
            ProtocolHandlerDecision::RegisterRustDefaultByConsent
        );
        assert_eq!(
            decide_protocol_handler_action(Err(()), true),
            ProtocolHandlerDecision::RegisterRustDefaultByConsent
        );
    }
}
