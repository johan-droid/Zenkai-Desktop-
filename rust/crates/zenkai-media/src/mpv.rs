use crate::{validate_media_url, MediaEngine, PlaybackState, TrackInfo};
use anyhow::Result;
use libloading::{Library, Symbol};
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_double, c_int, c_ulong, c_void};
use thiserror::Error;

#[repr(C)]
struct MpvHandle {
    _private: [u8; 0],
}

#[repr(C)]
struct MpvRenderContext {
    _private: [u8; 0],
}

#[repr(C)]
struct MpvRenderParam {
    param_type: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct MpvEvent {
    event_id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

#[repr(C)]
struct MpvEventEndFile {
    reason: c_int,
    error: c_int,
    playlist_entry_id: i64,
}

const MPV_EVENT_NONE: c_int = 0;
const MPV_EVENT_SHUTDOWN: c_int = 1;
const MPV_EVENT_END_FILE: c_int = 7;
const MPV_EVENT_FILE_LOADED: c_int = 8;
const MPV_END_FILE_REASON_EOF: c_int = 0;
const MPV_END_FILE_REASON_ERROR: c_int = 4;

const MPV_RENDER_PARAM_INVALID: c_int = 0;
const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
const MPV_RENDER_PARAM_SW_SIZE: c_int = 17;
const MPV_RENDER_PARAM_SW_FORMAT: c_int = 18;
const MPV_RENDER_PARAM_SW_STRIDE: c_int = 19;
const MPV_RENDER_PARAM_SW_POINTER: c_int = 20;

type FnClientApiVersion = unsafe extern "C" fn() -> c_ulong;
type FnCreate = unsafe extern "C" fn() -> *mut MpvHandle;
type FnInitialize = unsafe extern "C" fn(*mut MpvHandle) -> c_int;
type FnTerminateDestroy = unsafe extern "C" fn(*mut MpvHandle);
type FnCommand = unsafe extern "C" fn(*mut MpvHandle, *const *const c_char) -> c_int;
type FnSetPropertyString =
    unsafe extern "C" fn(*mut MpvHandle, *const c_char, *const c_char) -> c_int;
type FnGetPropertyString = unsafe extern "C" fn(*mut MpvHandle, *const c_char) -> *mut c_char;
type FnFree = unsafe extern "C" fn(*mut c_void);
type FnWaitEvent = unsafe extern "C" fn(*mut MpvHandle, c_double) -> *const MpvEvent;

type FnRenderCreate =
    unsafe extern "C" fn(*mut *mut MpvRenderContext, *mut MpvHandle, *mut MpvRenderParam) -> c_int;
type FnRenderFree = unsafe extern "C" fn(*mut MpvRenderContext);
type FnRender = unsafe extern "C" fn(*mut MpvRenderContext, *mut MpvRenderParam) -> c_int;

#[derive(Debug, Error)]
pub enum MpvError {
    #[error("libmpv shared library not found on system (install libmpv2 / libmpv-dev)")]
    LibraryMissing,
    #[error("libmpv symbol missing: {0}")]
    SymbolMissing(String),
    #[error("mpv API error code {0}")]
    ApiError(i32),
}

pub struct MpvEngine {
    _lib: Library,
    handle: *mut MpvHandle,
    render_ctx: *mut MpvRenderContext,
    api_version: u64,
    fn_terminate: FnTerminateDestroy,
    fn_command: FnCommand,
    fn_set_prop: FnSetPropertyString,
    fn_get_prop: FnGetPropertyString,
    fn_free: FnFree,
    fn_wait_event: FnWaitEvent,
    fn_render_free: Option<FnRenderFree>,
    fn_render: Option<FnRender>,
    state: PlaybackState,
    file_loaded: bool,
}

unsafe impl Send for MpvEngine {}

impl MpvEngine {
    pub fn open(hw_decode: bool) -> Result<Self> {
        // libmpv refuses to create a client in a non-"C" LC_NUMERIC locale:
        // mpv_create() returns NULL ("Non-C locale detected"). GUI toolkits
        // (GTK via gtk_init) call setlocale(LC_ALL, "") during app startup and
        // switch LC_NUMERIC to the user locale (e.g. en_US.UTF-8), which breaks
        // every subsequent MpvEngine::open in the process. Restore LC_NUMERIC
        // to "C" before creating the client. Rust's own formatting is
        // locale-independent, so this is safe for the rest of the process.
        unsafe {
            extern "C" {
                fn setlocale(category: c_int, locale: *const c_char) -> *mut c_char;
            }
            // glibc/POSIX LC_NUMERIC is 1; Windows defines it as 4.
            #[cfg(target_os = "windows")]
            const LC_NUMERIC_CAT: c_int = 4;
            #[cfg(not(target_os = "windows"))]
            const LC_NUMERIC_CAT: c_int = 1;
            setlocale(LC_NUMERIC_CAT, c"C".as_ptr());
        }

        let candidates: &[&str] = if cfg!(target_os = "windows") {
            &["mpv-2.dll", "libmpv-2.dll"]
        } else if cfg!(target_os = "macos") {
            &["libmpv.2.dylib", "libmpv.dylib"]
        } else {
            &["libmpv.so.2", "libmpv.so"]
        };

        let lib = candidates
            .iter()
            .find_map(|name| unsafe { Library::new(name).ok() })
            .ok_or(MpvError::LibraryMissing)?;

        unsafe {
            let api_ver: Symbol<FnClientApiVersion> = lib
                .get(b"mpv_client_api_version\0")
                .map_err(|e| MpvError::SymbolMissing(e.to_string()))?;
            let create: Symbol<FnCreate> = lib
                .get(b"mpv_create\0")
                .map_err(|e| MpvError::SymbolMissing(e.to_string()))?;
            let init: Symbol<FnInitialize> = lib
                .get(b"mpv_initialize\0")
                .map_err(|e| MpvError::SymbolMissing(e.to_string()))?;
            let terminate: Symbol<FnTerminateDestroy> = lib
                .get(b"mpv_terminate_destroy\0")
                .map_err(|e| MpvError::SymbolMissing(e.to_string()))?;
            let command: Symbol<FnCommand> = lib
                .get(b"mpv_command\0")
                .map_err(|e| MpvError::SymbolMissing(e.to_string()))?;
            let set_prop: Symbol<FnSetPropertyString> = lib
                .get(b"mpv_set_property_string\0")
                .map_err(|e| MpvError::SymbolMissing(e.to_string()))?;
            let get_prop: Symbol<FnGetPropertyString> = lib
                .get(b"mpv_get_property_string\0")
                .map_err(|e| MpvError::SymbolMissing(e.to_string()))?;
            let free: Symbol<FnFree> = lib
                .get(b"mpv_free\0")
                .map_err(|e| MpvError::SymbolMissing(e.to_string()))?;
            let wait_event: Symbol<FnWaitEvent> = lib
                .get(b"mpv_wait_event\0")
                .map_err(|e| MpvError::SymbolMissing(e.to_string()))?;

            #[allow(clippy::unnecessary_cast)]
            let api_version = api_ver() as u64;
            let handle = create();
            if handle.is_null() {
                anyhow::bail!("mpv_create returned null");
            }

            let term_fn = *terminate;
            let cmd_fn = *command;
            let set_fn = *set_prop;
            let get_fn = *get_prop;
            let free_fn = *free;
            let wait_fn = *wait_event;

            let set_opt = |k: &str, v: &str| {
                if let (Ok(ck), Ok(cv)) = (CString::new(k), CString::new(v)) {
                    set_fn(handle, ck.as_ptr(), cv.as_ptr());
                }
            };
            set_opt("vo", "libmpv");
            if let Ok(ao) = std::env::var("ZENKAI_MPV_AO") {
                if !ao.trim().is_empty() {
                    set_opt("ao", ao.trim());
                }
            }
            set_opt("hwdec", if hw_decode { "auto-safe" } else { "no" });
            set_opt("terminal", "no");
            set_opt("sub-ass", "yes");
            set_opt("sub-visibility", "yes");

            let rc = init(handle);
            if rc < 0 {
                term_fn(handle);
                return Err(MpvError::ApiError(rc).into());
            }

            // Optional SW render context for embedded video+subtitle frame extraction
            let mut render_ctx: *mut MpvRenderContext = std::ptr::null_mut();
            let mut fn_render_free = None;
            let mut fn_render = None;

            if let (Ok(rc_create), Ok(rc_free), Ok(rc_render)) = (
                lib.get::<FnRenderCreate>(b"mpv_render_context_create\0"),
                lib.get::<FnRenderFree>(b"mpv_render_context_free\0"),
                lib.get::<FnRender>(b"mpv_render_context_render\0"),
            ) {
                let sw_api = CString::new("sw")?;
                let mut params = [
                    MpvRenderParam {
                        param_type: MPV_RENDER_PARAM_API_TYPE,
                        data: sw_api.as_ptr() as *mut c_void,
                    },
                    MpvRenderParam {
                        param_type: MPV_RENDER_PARAM_INVALID,
                        data: std::ptr::null_mut(),
                    },
                ];
                if rc_create(&mut render_ctx, handle, params.as_mut_ptr()) >= 0
                    && !render_ctx.is_null()
                {
                    fn_render_free = Some(*rc_free);
                    fn_render = Some(*rc_render);
                }
            }

            Ok(Self {
                _lib: lib,
                handle,
                render_ctx,
                api_version,
                fn_terminate: term_fn,
                fn_command: cmd_fn,
                fn_set_prop: set_fn,
                fn_get_prop: get_fn,
                fn_free: free_fn,
                fn_wait_event: wait_fn,
                fn_render_free,
                fn_render,
                state: PlaybackState::Idle,
                file_loaded: false,
            })
        }
    }

    pub fn api_version(&self) -> u64 {
        self.api_version
    }

    pub fn is_file_loaded(&self) -> bool {
        self.file_loaded
    }

    pub fn has_render_context(&self) -> bool {
        !self.render_ctx.is_null()
    }

    fn cmd(&self, args: &[&str]) -> Result<()> {
        let cstrings: Vec<CString> = args
            .iter()
            .map(|s| CString::new(*s))
            .collect::<std::result::Result<_, _>>()?;
        let mut ptrs: Vec<*const c_char> = cstrings.iter().map(|s| s.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        let rc = unsafe { (self.fn_command)(self.handle, ptrs.as_ptr()) };
        if rc < 0 {
            return Err(MpvError::ApiError(rc).into());
        }
        Ok(())
    }

    pub fn set_prop(&self, name: &str, value: &str) -> Result<()> {
        let k = CString::new(name)?;
        let v = CString::new(value)?;
        let rc = unsafe { (self.fn_set_prop)(self.handle, k.as_ptr(), v.as_ptr()) };
        if rc < 0 {
            return Err(MpvError::ApiError(rc).into());
        }
        Ok(())
    }

    pub fn get_prop(&self, name: &str) -> Option<String> {
        let k = CString::new(name).ok()?;
        unsafe {
            let ptr = (self.fn_get_prop)(self.handle, k.as_ptr());
            if ptr.is_null() {
                return None;
            }
            let out = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            (self.fn_free)(ptr.cast());
            Some(out)
        }
    }

    pub fn poll_events(&mut self, timeout_secs: f64) {
        let mut t = timeout_secs;
        loop {
            let ev = unsafe { &*(self.fn_wait_event)(self.handle, t) };
            t = 0.0;
            match ev.event_id {
                MPV_EVENT_NONE => break,
                MPV_EVENT_FILE_LOADED => {
                    self.file_loaded = true;
                    if matches!(self.state, PlaybackState::Loading | PlaybackState::Idle) {
                        self.state = PlaybackState::Playing;
                    }
                }
                MPV_EVENT_END_FILE => {
                    self.file_loaded = false;
                    if !ev.data.is_null() {
                        let end = unsafe { &*(ev.data as *const MpvEventEndFile) };
                        if end.reason == MPV_END_FILE_REASON_ERROR {
                            self.state = PlaybackState::Error(format!(
                                "mpv playback error code {}",
                                end.error
                            ));
                        } else if end.reason == MPV_END_FILE_REASON_EOF {
                            self.state = PlaybackState::Ended;
                        }
                    }
                }
                MPV_EVENT_SHUTDOWN => {
                    self.state = PlaybackState::Idle;
                    break;
                }
                _ => {}
            }
        }
    }

    pub fn tracks(&self) -> Vec<TrackInfo> {
        let count: usize = self
            .get_prop("track-list/count")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let mut out = Vec::new();
        for i in 0..count {
            let id = self
                .get_prop(&format!("track-list/{i}/id"))
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            let kind = self
                .get_prop(&format!("track-list/{i}/type"))
                .unwrap_or_else(|| "unknown".to_string());
            let lang = self
                .get_prop(&format!("track-list/{i}/lang"))
                .filter(|s| !s.is_empty());
            let title = self
                .get_prop(&format!("track-list/{i}/title"))
                .filter(|s| !s.is_empty());
            let codec = self
                .get_prop(&format!("track-list/{i}/codec"))
                .filter(|s| !s.is_empty());
            let selected = self
                .get_prop(&format!("track-list/{i}/selected"))
                .as_deref()
                == Some("yes");
            let external = self
                .get_prop(&format!("track-list/{i}/external"))
                .as_deref()
                == Some("yes");
            out.push(TrackInfo {
                id,
                kind,
                lang,
                title,
                codec,
                selected,
                external,
            });
        }
        out
    }

    pub fn audio_tracks(&self) -> Vec<TrackInfo> {
        self.tracks()
            .into_iter()
            .filter(|t| t.kind == "audio")
            .collect()
    }

    pub fn subtitle_tracks(&self) -> Vec<TrackInfo> {
        self.tracks()
            .into_iter()
            .filter(|t| t.kind == "sub")
            .collect()
    }

    pub fn video_tracks(&self) -> Vec<TrackInfo> {
        self.tracks()
            .into_iter()
            .filter(|t| t.kind == "video")
            .collect()
    }

    /// Applies a saved preference (`"#2 · ..."`, `"jpn"`, `"English"`, or `"Off"`) ONLY when a
    /// compatible track actually exists in the current media's `track-list`.
    /// Returns the resulting active UI label (or `"Off"` / `"None"`).
    pub fn select_compatible_track_preference(&mut self, kind: &str, pref: &str) -> String {
        if kind == "sub" && pref.eq_ignore_ascii_case("off") {
            let _ = self.set_subtitle_track(None);
            return "Off".to_string();
        }
        let tracks: Vec<TrackInfo> = self
            .tracks()
            .into_iter()
            .filter(|t| t.kind == kind)
            .collect();
        if tracks.is_empty() {
            return if kind == "sub" {
                "Off".to_string()
            } else {
                "None".to_string()
            };
        }

        let matched = tracks.iter().find(|t| {
            t.display_label() == pref
                || t.lang
                    .as_deref()
                    .is_some_and(|l| l.eq_ignore_ascii_case(pref))
                || t.title
                    .as_deref()
                    .is_some_and(|title| title.eq_ignore_ascii_case(pref))
                || TrackInfo::parse_id_from_label(pref) == Some(t.id)
        });

        if let Some(target) = matched {
            if kind == "audio" {
                let _ = self.set_audio_track(target.id);
            } else if kind == "sub" {
                let _ = self.set_subtitle_track(Some(target.id));
            }
            return target.display_label();
        }

        tracks
            .iter()
            .find(|t| t.selected)
            .map(TrackInfo::display_label)
            .unwrap_or_else(|| {
                if kind == "sub" {
                    "Off".to_string()
                } else {
                    tracks[0].display_label()
                }
            })
    }

    /// Renders the current video frame + ASS/SRT subtitles into RGBA bytes.
    pub fn render_rgba_frame(&self, width: u32, height: u32) -> Result<Vec<u8>> {
        let (Some(render_fn), false) = (self.fn_render, self.render_ctx.is_null()) else {
            anyhow::bail!("mpv SW render context unavailable");
        };
        let mut size = [width as c_int, height as c_int];
        let mut stride: usize = (width as usize) * 4;
        let mut buf = vec![0u8; stride * (height as usize)];
        let fmt = CString::new("rgb0")?;
        let mut params = [
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_SW_SIZE,
                data: size.as_mut_ptr().cast(),
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_SW_FORMAT,
                data: fmt.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_SW_STRIDE,
                data: (&mut stride as *mut usize).cast(),
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_SW_POINTER,
                data: buf.as_mut_ptr().cast(),
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        let rc = unsafe { render_fn(self.render_ctx, params.as_mut_ptr()) };
        if rc < 0 {
            return Err(MpvError::ApiError(rc).into());
        }
        // Normalize padding byte to opaque alpha = 255
        for px in buf.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        Ok(buf)
    }

    pub fn set_mute(&mut self, muted: bool) -> Result<()> {
        self.set_prop("mute", if muted { "yes" } else { "no" })
    }

    pub fn set_speed(&mut self, speed: f64) -> Result<()> {
        self.set_prop("speed", &format!("{:.2}", speed.clamp(0.25, 4.0)))
    }

    /// Attaches an external subtitle track (local path or validated remote URL).
    ///
    /// mpv rejects `sub-add` with `MPV_ERROR_COMMAND` (-12) while no file is
    /// active: the command targets the current playback core, which does not
    /// exist in the idle state. Previously this surfaced as a raw `-12` API
    /// error (observed on the live Stremio E2E path when a remote stream had
    /// not yet reached `file-loaded`); the failure mode is now an explicit,
    /// self-describing error and the caller can retry after load completes.
    pub fn add_external_subtitle(&mut self, url_or_path: &str) -> Result<()> {
        validate_media_url(url_or_path)?;
        if !self.file_loaded {
            return Err(anyhow::anyhow!(
                "cannot add external subtitle: no media file is loaded (mpv sub-add requires an active playback core); load media first, then retry"
            ));
        }
        self.cmd(&["sub-add", url_or_path, "select"])
    }

    pub fn set_subtitle_delay(&mut self, delay_secs: f64) -> Result<()> {
        self.set_prop(
            "sub-delay",
            &format!("{:.3}", delay_secs.clamp(-60.0, 60.0)),
        )
    }

    pub fn set_stream_referer(&mut self, referer: Option<&str>) -> Result<()> {
        if let Some(r) = referer.map(str::trim).filter(|s| !s.is_empty()) {
            validate_media_url(r)?;
            self.set_prop("referrer", r)?;
        }
        Ok(())
    }

    pub fn time_pos(&self) -> Option<f64> {
        self.get_prop("time-pos").and_then(|s| s.parse().ok())
    }

    pub fn duration(&self) -> Option<f64> {
        self.get_prop("duration").and_then(|s| s.parse().ok())
    }

    pub fn is_buffering(&self) -> bool {
        self.get_prop("paused-for-cache").as_deref() == Some("yes")
    }

    pub fn hwdec_current(&self) -> Option<String> {
        self.get_prop("hwdec-current")
    }
}

impl MediaEngine for MpvEngine {
    fn load(&mut self, url: &str) -> Result<()> {
        validate_media_url(url)?;
        self.file_loaded = false;
        self.state = PlaybackState::Loading;
        self.cmd(&["loadfile", url, "replace"])?;
        Ok(())
    }

    fn play(&mut self) -> Result<()> {
        self.set_prop("pause", "no")?;
        self.state = PlaybackState::Playing;
        Ok(())
    }

    fn pause(&mut self) -> Result<()> {
        self.set_prop("pause", "yes")?;
        self.state = PlaybackState::Paused;
        Ok(())
    }

    fn seek_seconds(&mut self, pos: f64) -> Result<()> {
        self.cmd(&["seek", &format!("{pos:.3}"), "absolute+exact"])
    }

    fn set_volume(&mut self, vol: u8) -> Result<()> {
        self.set_prop("volume", &vol.min(150).to_string())
    }

    fn set_audio_track(&mut self, id: i64) -> Result<()> {
        self.set_prop("aid", &id.to_string())
    }

    fn set_subtitle_track(&mut self, id: Option<i64>) -> Result<()> {
        match id {
            Some(i) => self.set_prop("sid", &i.to_string()),
            None => self.set_prop("sid", "no"),
        }
    }

    fn state(&self) -> &PlaybackState {
        &self.state
    }
}

impl Drop for MpvEngine {
    fn drop(&mut self) {
        if !self.render_ctx.is_null() {
            if let Some(free_rc) = self.fn_render_free {
                unsafe { free_rc(self.render_ctx) };
            }
            self.render_ctx = std::ptr::null_mut();
        }
        if !self.handle.is_null() {
            unsafe {
                (self.fn_terminate)(self.handle);
            }
            self.handle = std::ptr::null_mut();
        }
    }
}
