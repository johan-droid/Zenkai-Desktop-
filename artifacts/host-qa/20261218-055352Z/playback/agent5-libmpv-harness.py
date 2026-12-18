#!/usr/bin/env python3
"""Agent 5 libmpv harness: mirrors rust/crates/zenkai-media/src/mpv.rs MpvEngine
option set / commands / sw render path against host libmpv.so.2 (mpv 0.37.0).
This is NOT the zenkai-ui binary; it exercises the same libmpv calls/properties
to measure track, seek, subtitle, EOF, and error behavior on this host."""

import ctypes, ctypes.util, json, os, sys, time, math, statistics

MPV = ctypes.CDLL("libmpv.so.2")


class MpvEvent(ctypes.Structure):
    _fields_ = [
        ("event_id", ctypes.c_int),
        ("error", ctypes.c_int),
        ("reply_userdata", ctypes.c_uint64),
        ("data", ctypes.c_void_p),
    ]


class EndFile(ctypes.Structure):
    _fields_ = [
        ("reason", ctypes.c_int),
        ("error", ctypes.c_int),
        ("playlist_entry_id", ctypes.c_int64),
        ("playlist_insert_id", ctypes.c_int64),
        ("playlist_insert_num_entries", ctypes.c_int),
    ]


class RenderParam(ctypes.Structure):
    _fields_ = [("param_type", ctypes.c_int), ("data", ctypes.c_void_p)]


MPV.mpv_wait_event.restype = ctypes.POINTER(MpvEvent)
MPV.mpv_wait_event.argtypes = [ctypes.c_void_p, ctypes.c_double]
MPV.mpv_get_property_string.restype = ctypes.c_void_p
MPV.mpv_get_property_string.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
MPV.mpv_set_property_string.argtypes = [
    ctypes.c_void_p,
    ctypes.c_char_p,
    ctypes.c_char_p,
]
MPV.mpv_set_option_string.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_char_p]
MPV.mpv_command.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_char_p)]
MPV.mpv_initialize.argtypes = [ctypes.c_void_p]
MPV.mpv_create.restype = ctypes.c_void_p
MPV.mpv_render_context_create.argtypes = [
    ctypes.POINTER(ctypes.c_void_p),
    ctypes.c_void_p,
    ctypes.POINTER(RenderParam),
]
MPV.mpv_render_context_render.argtypes = [ctypes.c_void_p, ctypes.POINTER(RenderParam)]
MPV.mpv_render_context_free.argtypes = [ctypes.c_void_p]
MPV.mpv_free.argtypes = [ctypes.c_void_p]
MPV.mpv_terminate_destroy.argtypes = [ctypes.c_void_p]

EV_NONE, EV_SHUTDOWN, EV_START_FILE, EV_END_FILE, EV_FILE_LOADED = 0, 1, 6, 7, 8
REASON_EOF, REASON_STOP, REASON_ERROR = 0, 2, 4
RP_INVALID, RP_API_TYPE, RP_SW_SIZE, RP_SW_FORMAT, RP_SW_STRIDE, RP_SW_POINTER = (
    0,
    1,
    17,
    18,
    19,
    20,
)


class Engine:
    def __init__(self, hw=True, ao=None):
        self.h = MPV.mpv_create()
        assert self.h

        def opt(k, v):
            MPV.mpv_set_option_string(self.h, k.encode(), v.encode())

        opt("vo", "libmpv")
        opt("ao", ao if ao is not None else os.environ.get("ZENKAI_MPV_AO", "null"))
        opt("hwdec", "auto-safe" if hw else "no")
        opt("terminal", "no")
        opt("sub-ass", "yes")
        opt("sub-visibility", "yes")
        opt("network-timeout", "15")
        opt("stream-lavf-o", "reconnect=1,reconnect_streamed=1,reconnect_delay_max=5")
        rc = MPV.mpv_initialize(self.h)
        assert rc >= 0, rc
        self.ctx = ctypes.c_void_p()
        api = ctypes.create_string_buffer(b"sw")
        params = (RenderParam * 2)(
            RenderParam(RP_API_TYPE, ctypes.cast(api, ctypes.c_void_p)),
            RenderParam(RP_INVALID, None),
        )
        rc = MPV.mpv_render_context_create(ctypes.byref(self.ctx), self.h, params)
        assert rc >= 0, rc
        self.loaded = False
        self.state = "idle"
        self.errors = []
        self.events = []

    def set(self, k, v):
        return MPV.mpv_set_property_string(self.h, k.encode(), v.encode())

    def get(self, k):
        p = MPV.mpv_get_property_string(self.h, k.encode())
        if not p:
            return None
        s = ctypes.string_at(p).decode("utf-8", "replace")
        MPV.mpv_free(p)
        return s

    def cmd(self, *args):
        arr = (ctypes.c_char_p * (len(args) + 1))(*[a.encode() for a in args], None)
        return MPV.mpv_command(self.h, arr)

    def poll(self, timeout=0.05):
        t = timeout
        while True:
            ev = MPV.mpv_wait_event(self.h, t)
            t = 0.0
            e = ev.contents
            if e.event_id == EV_NONE:
                break
            self.events.append(e.event_id)
            if e.event_id == EV_START_FILE:
                self.loaded = False
                if not self.state.startswith("error"):
                    self.state = "loading"
            elif e.event_id == EV_FILE_LOADED:
                self.loaded = True
                self.state = "paused" if self.get("pause") == "yes" else "playing"
            elif e.event_id == EV_END_FILE:
                self.loaded = False
                if e.data:
                    ef = ctypes.cast(e.data, ctypes.POINTER(EndFile)).contents
                    if ef.reason == REASON_ERROR:
                        self.state = f"error:code {ef.error}"
                        self.errors.append(ef.error)
                    elif ef.reason == REASON_EOF:
                        self.state = "ended"
                    elif ef.reason == REASON_STOP and self.state != "loading":
                        self.state = "idle"
            elif e.event_id == EV_SHUTDOWN:
                self.loaded = False
                self.state = "idle"
                break

    def load(self, url):
        self.loaded = False
        self.state = "loading"
        return self.cmd("loadfile", url, "replace")

    def render(self, w=1280, h=720):
        size = (ctypes.c_int * 2)(w, h)
        stride = ctypes.c_size_t(w * 4)
        buf = (ctypes.c_ubyte * (w * h * 4))()
        fmt = ctypes.create_string_buffer(b"rgb0")
        params = (RenderParam * 6)(
            RenderParam(RP_SW_SIZE, ctypes.cast(size, ctypes.c_void_p)),
            RenderParam(RP_SW_FORMAT, ctypes.cast(fmt, ctypes.c_void_p)),
            RenderParam(
                RP_SW_STRIDE, ctypes.cast(ctypes.byref(stride), ctypes.c_void_p)
            ),
            RenderParam(RP_SW_POINTER, ctypes.cast(buf, ctypes.c_void_p)),
            RenderParam(RP_INVALID, None),
            RenderParam(RP_INVALID, None),
        )
        rc = MPV.mpv_render_context_render(self.ctx, params)
        if rc < 0:
            return None
        return bytes(buf)[: w * h * 4]

    def tracks(self):
        n = int(self.get("track-list/count") or 0)
        out = []
        for i in range(n):
            out.append(
                {
                    "index": i,
                    "id": int(self.get(f"track-list/{i}/id") or 0),
                    "kind": self.get(f"track-list/{i}/type") or "unknown",
                    "lang": self.get(f"track-list/{i}/lang") or None,
                    "title": self.get(f"track-list/{i}/title") or None,
                    "codec": self.get(f"track-list/{i}/codec") or None,
                    "selected": self.get(f"track-list/{i}/selected") == "yes",
                    "external": self.get(f"track-list/{i}/external") == "yes",
                    "demux_w": self.get(f"track-list/{i}/demux-w"),
                    "demux_h": self.get(f"track-list/{i}/demux-h"),
                }
            )
        return out

    def wait_loaded(self, timeout=10.0):
        end = time.monotonic() + timeout
        while not self.loaded and time.monotonic() < end:
            self.poll(0.05)
            if self.state.startswith("error"):
                break
        return self.loaded

    def close(self):
        if self.ctx:
            MPV.mpv_render_context_free(self.ctx)
            self.ctx = None
        if self.h:
            MPV.mpv_terminate_destroy(self.h)
            self.h = None


def nonblack_count(buf):
    if not buf:
        return 0
    # sample every 4th pixel for speed
    c = 0
    for i in range(0, len(buf), 16):
        if buf[i] or buf[i + 1] or buf[i + 2]:
            c += 1
    return c


def diff_bytes(a, b):
    if not a or not b:
        return -1
    return sum(1 for i in range(0, len(a), 64) if a[i] != b[i])


def rss_kb():
    with open("/proc/self/status") as f:
        for l in f:
            if l.startswith("VmRSS:"):
                return int(l.split()[1])
    return 0


def gpu_busy():
    import glob

    for p in glob.glob("/sys/class/drm/*/device/gpu_busy_percent"):
        try:
            return int(open(p).read().strip())
        except Exception:
            pass
    return None


def cpu_ticks():
    with open("/proc/self/stat") as f:
        s = f.read()
    after = s.rsplit(")", 1)[1].split()
    return int(after[11]) + int(after[12])


def read_hwmon():
    import glob

    out = {}
    for d in glob.glob("/sys/class/hwmon/hwmon*"):
        try:
            name = open(d + "/name").read().strip()
            out[name] = int(open(d + "/temp1_input").read().strip()) / 1000.0
        except Exception:
            pass
    return out


FIX = "/tmp/hostqa-agent5-fixtures"
REPO = "/home/ashutoshsahoo/Downloads/Zenkai Desktop"
results = {}


def section(name, fn):
    t0 = time.monotonic()
    try:
        r = fn()
        r["_wall_s"] = round(time.monotonic() - t0, 3)
    except Exception as e:
        r = {"exception": repr(e), "_wall_s": round(time.monotonic() - t0, 3)}
    results[name] = r


# 1. hw decode vs sw decode on repo 1440p fixture + generated multi.mkv
def decode_run(path, hw, secs=3.0, label=""):
    e = Engine(hw=hw)
    rc = e.load(path)
    ok = e.wait_loaded()
    if not ok:
        out = {"loaded": False, "state": e.state, "load_rc": rc}
        e.close()
        return out
    # allow first frame
    e.poll(0.05)
    hwdec = e.get("hwdec-current")
    hwdec_active = e.get("hwdec-active")
    dur = e.get("duration")
    frames = []
    times = []
    t0 = time.monotonic()
    pos0 = e.get("time-pos")
    busy = []
    rss0 = rss_kb()
    cpu0 = cpu_ticks()
    while time.monotonic() - t0 < secs:
        tf = time.monotonic()
        e.poll(0.0)
        buf = e.render(1280, 720)
        times.append((time.monotonic() - tf) * 1000.0)
        frames.append(buf is not None)
        if len(times) % 10 == 0:
            b = gpu_busy()
            if b is not None:
                busy.append(b)
    el = time.monotonic() - t0
    cpu = (cpu_ticks() - cpu0) / os.sysconf("SC_CLK_TCK") / el * 100.0
    pos1 = e.get("time-pos")
    out = {
        "path": path,
        "hw_requested": hw,
        "loaded": True,
        "hwdec_current": hwdec,
        "hwdec_active": hwdec_active,
        "duration_s": float(dur) if dur else None,
        "frame_w_h": [e.get("width"), e.get("height")],
        "pix_fmt": e.get("video-format"),
        "render_ok_frames": sum(1 for f in frames if f),
        "render_fail_frames": sum(1 for f in frames if not f),
        "loop_frames": len(frames),
        "loop_elapsed_s": round(el, 3),
        "fps": round(len(frames) / el, 2),
        "avg_ms": round(statistics.mean(times), 3),
        "p99_ms": round(sorted(times)[int(len(times) * 0.99)], 3),
        "max_ms": round(max(times), 3),
        "time_pos_start": float(pos0) if pos0 else None,
        "time_pos_end": float(pos1) if pos1 else None,
        "pos_advance_s": round(float(pos1) - float(pos0), 3) if pos0 and pos1 else None,
        "cpu_percent": round(cpu, 1),
        "rss_kb": rss_kb(),
        "rss_delta_kb": rss_kb() - rss0,
        "avg_gpu_busy_percent": round(sum(busy) / len(busy), 1) if busy else None,
        "temps_c": read_hwmon(),
        "drop_frame_count": e.get("frame-drop-count"),
        "decoder_drop_count": e.get("decoder-frame-drop-count"),
        "label": label,
    }
    e.close()
    return out


section(
    "decode_1440p_hw_auto_safe",
    lambda: decode_run(REPO + "/tests/e2e/fixtures/test-1440p.mp4", True),
)
section(
    "decode_1440p_sw_forced",
    lambda: decode_run(REPO + "/tests/e2e/fixtures/test-1440p.mp4", False),
)
section("decode_multi_mkv_hw_auto_safe", lambda: decode_run(FIX + "/multi.mkv", True))
section("decode_multi_mkv_sw_forced", lambda: decode_run(FIX + "/multi.mkv", False))


# 2. Tracks, pause/play, seek, EOF, stop/close
def control_run():
    e = Engine(hw=True)
    e.load(FIX + "/multi.mkv")
    out = {}
    out["load_state_before_events"] = e.state
    out["loaded"] = e.wait_loaded()
    out["state_after_file_loaded"] = e.state
    e.poll(0.05)
    out["duration"] = float(e.get("duration") or 0)
    out["hwdec_current"] = e.get("hwdec-current")
    out["tracks"] = e.tracks()
    out["aid"] = e.get("aid")
    out["sid"] = e.get("sid")
    out["vid"] = e.get("vid")
    buf = e.render(640, 360)
    out["first_frame_nonblack_sampled_px"] = nonblack_count(buf)
    out["first_frame_bytes"] = len(buf) if buf else 0

    # Pause/play
    e.poll(0.02)
    pos_a = float(e.get("time-pos") or 0)
    time.sleep(0.4)
    e.poll(0.02)
    pos_b = float(e.get("time-pos") or 0)
    rc_pause = e.set("pause", "yes")
    e.poll(0.02)
    p0 = float(e.get("time-pos") or 0)
    for _ in range(30):
        e.render(640, 360)
        time.sleep(0.02)
        e.poll(0.0)
    p1 = float(e.get("time-pos") or 0)
    rc_play = e.set("pause", "no")
    e.poll(0.02)
    for _ in range(30):
        e.render(640, 360)
        time.sleep(0.02)
        e.poll(0.0)
    p2 = float(e.get("time-pos") or 0)
    out["pause_play"] = {
        "progression_before_pause_s": round(pos_b - pos_a, 3),
        "pause_rc": rc_pause,
        "paused_prop": e.get("pause"),
        "paused_pos_start": round(p0, 3),
        "paused_pos_end": round(p1, 3),
        "drift_while_paused_s": round(p1 - p0, 3),
        "play_rc": rc_play,
        "resumed_pos": round(p2, 3),
        "advance_after_resume_s": round(p2 - p1, 3),
    }

    # Forward seek exact to 4.5
    def seek_and_measure(target):
        t0 = time.monotonic()
        rc = e.cmd("seek", f"{target:.3f}", "absolute+exact")
        arrived = None
        pos = None
        while time.monotonic() - t0 < 2.0:
            e.poll(0.01)
            p = e.get("time-pos")
            if p:
                pos = float(p)
                if abs(pos - target) < 0.25:
                    arrived = time.monotonic() - t0
                    break
            e.render(640, 360)
        return {
            "target": target,
            "rc": rc,
            "arrived_s": round(arrived, 3) if arrived is not None else None,
            "pos": round(pos, 3) if pos is not None else None,
            "elapsed": round(time.monotonic() - t0, 3),
        }

    out["seek_forward_4_5"] = seek_and_measure(4.5)
    # render after seek
    b = e.render(640, 360)
    out["seek_forward_frame_nonblack_px"] = nonblack_count(b)
    out["seek_backward_1_0"] = seek_and_measure(1.0)
    # scrub sequence
    scrub = []
    for tgt in (2.5, 4.0, 1.5, 3.0):
        scrub.append(seek_and_measure(tgt))
    out["scrub"] = scrub
    # malformed seeks (as would reach libmpv; app clamps NaN in Rust layer)
    out["seek_beyond_duration"] = seek_and_measure(999.0)
    out["seek_negative_raw"] = {"rc": e.cmd("seek", "-5.000", "absolute+exact")}
    out["seek_nan_raw"] = {"rc": e.cmd("seek", "nan", "absolute+exact")}
    out["state_after_malformed"] = e.state

    # Track selection: audio id 2, sub id 1, sub id 2, sid no
    sel = {}
    sel["aid_set_2_rc"] = e.set("aid", "2")
    e.poll(0.05)
    sel["aid_after"] = e.get("aid")
    sel["audio_selected_after"] = [
        (t["id"], t["selected"], t["title"], t["lang"])
        for t in e.tracks()
        if t["kind"] == "audio"
    ]
    sel["sid_set_1_rc"] = e.set("sid", "1")
    e.poll(0.05)
    sel["sid_after"] = e.get("sid")
    sel["sub_selected_after"] = [
        (t["id"], t["selected"], t["title"], t["lang"])
        for t in e.tracks()
        if t["kind"] == "sub"
    ]
    # Subtitle visibility: compare rendered frames with subs off vs on at ~1.0s
    sel["sid_no_rc"] = e.set("sid", "no")
    e.poll(0.05)
    seek_and_measure(0.6)
    frame_nosub = e.render(640, 360)
    sel["sid_1_rc"] = e.set("sid", "1")
    e.poll(0.05)
    seek_and_measure(0.6)
    frame_sub = e.render(640, 360)
    sel["subtitle_on_vs_off_diff_sampled"] = diff_bytes(frame_sub, frame_nosub)
    sel["subtitle_on_nonblack_px"] = nonblack_count(frame_sub)
    sel["subtitle_off_nonblack_px"] = nonblack_count(frame_nosub)
    out["track_selection"] = sel

    # External subtitle add (good) and bad
    ext = {}
    ext["sub_add_good_rc"] = e.cmd("sub-add", FIX + "/ext_good.srt", "select")
    e.poll(0.1)
    ext["tracks_after_ext"] = [
        (t["id"], t["kind"], t["external"], t["title"], t["selected"])
        for t in e.tracks()
    ]
    ext["sid_after_ext"] = e.get("sid")
    seek_and_measure(0.6)
    frame_ext = e.render(640, 360)
    ext["ext_sub_vs_off_diff_sampled"] = diff_bytes(frame_ext, frame_nosub)
    ext["sub_add_bad_content_rc"] = e.cmd("sub-add", FIX + "/ext_bad.srt", "select")
    e.poll(0.1)
    ext["sub_add_missing_file_rc"] = e.cmd("sub-add", FIX + "/nope.srt", "select")
    e.poll(0.1)
    ext["sub_add_http_loopback_rc"] = e.cmd(
        "sub-add", "http://127.0.0.1:9/x.srt", "select"
    )
    e.poll(0.1)
    out["external_subtitles"] = ext

    # Speed / mute / volume properties (app setters)
    out["props"] = {
        "speed_set_1_5_rc": e.set("speed", "1.50"),
        "speed": e.get("speed"),
        "mute_rc": e.set("mute", "yes"),
        "mute": e.get("mute"),
        "volume_rc": e.set("volume", "80"),
        "volume": e.get("volume"),
    }

    # Seek near end then play to EOF
    e.set("speed", "1.0")
    e.set("pause", "no")
    seek_and_measure(5.2)
    eof_t0 = time.monotonic()
    eof_at = None
    while time.monotonic() - eof_t0 < 3.0:
        e.poll(0.02)
        e.render(640, 360)
        if e.state == "ended":
            eof_at = time.monotonic() - eof_t0
            break
    out["eof"] = {
        "reached": e.state == "ended",
        "after_s": round(eof_at, 3) if eof_at is not None else None,
        "state": e.state,
        "eof_reached_prop": e.get("eof-reached"),
        "loaded_flag": e.loaded,
        "file_loaded_after_eof": e.loaded,
    }
    # Play after EOF: app play() rejects only if state Error; check libmpv behavior
    rc_play_after_eof = e.set("pause", "no")
    out["play_after_eof"] = {"set_pause_rc": rc_play_after_eof, "state": e.state}
    # Render after EOF
    post = e.render(320, 180)
    out["render_after_eof_ok"] = post is not None

    e.close()
    out["closed"] = True
    return out


section("control_tracks_seek_eof", control_run)


# 3. Errors on load
def error_run(path, hw=True):
    e = Engine(hw=hw)
    t0 = time.monotonic()
    rc = e.load(path)
    loaded = e.wait_loaded(10.0)
    el = time.monotonic() - t0
    res = {
        "path": path,
        "load_rc": rc,
        "loaded": loaded,
        "state_after": e.state,
        "error_codes": e.errors,
        "time_to_error_s": round(el, 3),
        "render_ok": e.render(320, 180) is not None,
        "duration": e.get("duration"),
    }
    # after error, set pause=no etc. (bridge play would bail earlier in Rust for state Error)
    res["set_pause_rc"] = e.set("pause", "no")
    e.close()
    res["closed"] = True
    return res


for nm, p in [
    ("error_missing_file", FIX + "/missing.mp4"),
    ("error_corrupt_file", FIX + "/corrupt.mp4"),
    ("error_text_file", FIX + "/notmedia.txt"),
    ("error_directory", FIX),
]:
    section(nm, lambda p=p: error_run(p))


# 4. Mid-playback failure: valid playing -> replace with corrupt
def midplayback_failure():
    e = Engine(hw=True)
    e.load(FIX + "/simple.mp4")
    ok = e.wait_loaded()
    res = {"initial_loaded": ok}
    b = e.render(640, 360)
    res["initial_nonblack_px"] = nonblack_count(b)
    e.poll(0.02)
    res["pos_before"] = float(e.get("time-pos") or 0)
    res["load_corrupt_rc"] = e.load(FIX + "/corrupt.mp4")
    end = time.monotonic() + 5
    while time.monotonic() < end and not e.state.startswith("error"):
        e.poll(0.05)
    res["state_after_corrupt"] = e.state
    res["error_codes"] = e.errors
    res["loaded_flag"] = e.loaded
    res["render_after_error_ok"] = e.render(320, 180) is not None
    # reload a good file after an error should recover
    e.load(FIX + "/multi.mkv")
    res["recovered_load"] = e.wait_loaded(5.0)
    res["recovered_state"] = e.state
    e.close()
    res["closed"] = True
    return res


section("mid_playback_failure_and_recovery", midplayback_failure)


# 5. External subtitle before load (app add_external_subtitle guard analog: raw libmpv behavior)
def sub_before_load():
    e = Engine(hw=True)
    res = {
        "raw_sub_add_before_load_rc": e.cmd("sub-add", FIX + "/ext_good.srt", "select")
    }
    e.close()
    return res


section("sub_add_before_load", sub_before_load)

# 6. Force VA-API unavailable (LIBVA_DRIVER_NAME bogus) child process test for graceful fallback
# 7. tiny.mp4 control + EOF via natural playback (no seeks) for timeline verification
def natural_eof():
    e = Engine(hw=True)
    e.load(FIX + "/simple.mp4")
    ok = e.wait_loaded()
    res = {
        "loaded": ok,
        "duration": float(e.get("duration") or 0),
        "hwdec": e.get("hwdec-current"),
    }
    t0 = time.monotonic()
    positions = []
    last = -1
    while time.monotonic() - t0 < 8:
        e.poll(0.02)
        b = e.render(640, 360)
        p = e.get("time-pos")
        if p:
            pf = float(p)
            if pf - last >= 0.9 or not positions:
                positions.append(round(pf, 2))
                last = pf
        if e.state == "ended":
            break
    res["eof_reached"] = e.state == "ended"
    res["eof_wall_s"] = round(time.monotonic() - t0, 2)
    res["sampled_positions"] = positions[:12]
    e.close()
    return res


section("natural_playback_eof_simple_mp4", natural_eof)

print(json.dumps(results, indent=2))
