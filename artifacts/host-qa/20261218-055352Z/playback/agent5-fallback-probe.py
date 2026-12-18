#!/usr/bin/env python3
"""Agent 5 libmpv fallback probe: mirrors MpvEngine::open(true) with a broken
VA-API driver env to observe auto-safe -> software decode fallback."""

import ctypes, json, os, statistics, time, glob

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
MPV.mpv_terminate_destroy.argtypes = [ctypes.c_void_p]
MPV.mpv_free.argtypes = [ctypes.c_void_p]

FIX = "/tmp/hostqa-agent5-fixtures"
REPO = "/home/ashutoshsahoo/Downloads/Zenkai Desktop"
path = REPO + "/tests/e2e/fixtures/test-1440p.mp4"
h = MPV.mpv_create()
for k, v in [
    ("vo", "libmpv"),
    ("ao", "null"),
    ("hwdec", "auto-safe"),
    ("terminal", "no"),
    ("sub-ass", "yes"),
    ("sub-visibility", "yes"),
    ("network-timeout", "15"),
    ("stream-lavf-o", "reconnect=1,reconnect_streamed=1,reconnect_delay_max=5"),
]:
    MPV.mpv_set_option_string(h, k.encode(), v.encode())
assert MPV.mpv_initialize(h) >= 0
ctx = ctypes.c_void_p()
api = ctypes.create_string_buffer(b"sw")
params = (RenderParam * 2)(
    RenderParam(1, ctypes.cast(api, ctypes.c_void_p)), RenderParam(0, None)
)
assert MPV.mpv_render_context_create(ctypes.byref(ctx), h, params) >= 0


def get(k):
    p = MPV.mpv_get_property_string(h, k.encode())
    if not p:
        return None
    s = ctypes.string_at(p).decode()
    MPV.mpv_free(p)
    return s


def cmd(*a):
    arr = (ctypes.c_char_p * (len(a) + 1))(*[x.encode() for x in a], None)
    return MPV.mpv_command(h, arr)


def poll(t=0.05):
    while True:
        ev = MPV.mpv_wait_event(h, t)
        t = 0.0
        if ev.contents.event_id == 0:
            break
        if ev.contents.event_id == 8:
            poll.loaded = True


loaded = False
cmd("loadfile", path, "replace")
t0 = time.time()
while not loaded and time.time() - t0 < 10:
    ev = MPV.mpv_wait_event(h, 0.05)
    if ev.contents.event_id == 8:
        loaded = True
    if ev.contents.event_id == 7:
        ef = ctypes.cast(ev.contents.data, ctypes.POINTER(EndFile)).contents
        if ef.reason == 4:
            break
hw = get("hwdec-current")
frames = 0
times = []
p0 = get("time-pos")
busy = []
size = (ctypes.c_int * 2)(1280, 720)
stride = ctypes.c_size_t(1280 * 4)
buf = (ctypes.c_ubyte * (1280 * 720 * 4))()
fmt = ctypes.create_string_buffer(b"rgb0")
rp = (RenderParam * 6)(
    RenderParam(17, ctypes.cast(size, ctypes.c_void_p)),
    RenderParam(18, ctypes.cast(fmt, ctypes.c_void_p)),
    RenderParam(19, ctypes.cast(ctypes.byref(stride), ctypes.c_void_p)),
    RenderParam(20, ctypes.cast(buf, ctypes.c_void_p)),
    RenderParam(0, None),
    RenderParam(0, None),
)
t0 = time.monotonic()
while time.monotonic() - t0 < 2.0:
    tf = time.monotonic()
    while True:
        if MPV.mpv_wait_event(h, 0.0).contents.event_id == 0:
            break
    rc = MPV.mpv_render_context_render(ctx, rp)
    times.append((time.monotonic() - tf) * 1000)
    frames += rc >= 0
    if len(times) % 10 == 0:
        for p in glob.glob("/sys/class/drm/*/device/gpu_busy_percent"):
            try:
                busy.append(int(open(p).read().strip()))
            except Exception:
                pass
el = time.monotonic() - t0
p1 = get("time-pos")
out = {
    "path": path,
    "env_LIBVA_DRIVER_NAME": os.environ.get("LIBVA_DRIVER_NAME"),
    "env_LIBVA_DRIVERS_PATH": os.environ.get("LIBVA_DRIVERS_PATH"),
    "loaded": loaded,
    "hwdec_current": hw,
    "render_ok_frames": frames,
    "fps": round(frames / el, 2),
    "avg_ms": round(statistics.mean(times), 2),
    "p99_ms": round(sorted(times)[int(len(times) * 0.99)], 2),
    "time_pos_start": float(p0) if p0 else None,
    "time_pos_end": float(p1) if p1 else None,
    "avg_gpu_busy": round(sum(busy) / len(busy), 1) if busy else None,
    "frame_drop": get("frame-drop-count"),
    "decoder_drop": get("decoder-frame-drop-count"),
}
MPV.mpv_render_context_free(ctx)
MPV.mpv_terminate_destroy(h)
print(json.dumps(out, indent=2))
