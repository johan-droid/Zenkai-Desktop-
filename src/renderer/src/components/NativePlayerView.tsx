import { useEffect, useMemo, useRef, useState } from 'react'
import {
  applyFrameDimensions,
  clampVolumePercent,
  NATIVE_FRAME_REQUEST_H,
  NATIVE_FRAME_REQUEST_W,
  nativeFrameUrl,
  nativePlayerOverlayStatus,
  normalizeNativeSubtitleUrl,
  trackLabel,
  type NativePlayableSource,
  type NativePlayerState,
} from '../lib/nativePlayer'

/**
 * Native libmpv playback overlay (Rust desktop app only).
 *
 * Audio is played by mpv itself; video frames are fetched as raw RGBA from
 * the binary zenkai-app://localhost/__player-frame endpoint and drawn to a
 * canvas. When the user enables Zenkai Vision, the bridge applies the Anime4K
 * GPU upscale before readback (fail-safe: on GPU failure frames fall back to
 * the normal render and playback continues).
 *
 * This component owns its own transport controls; the underlying CinePlayer
 * (HTML5/hls.js) stays paused for the duration of native playback.
 */

const CANVAS_W = NATIVE_FRAME_REQUEST_W
const CANVAS_H = NATIVE_FRAME_REQUEST_H

const SPEEDS = [0.5, 1, 1.25, 1.5, 2]

export interface NativePlayerViewProps {
  source: NativePlayableSource
  title?: string
  subtitle?: string
  startPosition?: number
  directSubtitles?: { id: string; label: string; url: string }[]
  onProgress?: (pos: number, dur: number) => void
  onEnded?: () => void
  onClose: () => void
}

function fmtTime(s: number): string {
  if (!Number.isFinite(s) || s < 0) return '0:00'
  const m = Math.floor(s / 60)
  const sec = Math.floor(s % 60)
  return `${m}:${String(sec).padStart(2, '0')}`
}

export default function NativePlayerView({
  source,
  title,
  subtitle,
  startPosition,
  directSubtitles,
  onProgress,
  onEnded,
  onClose,
}: NativePlayerViewProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null)
  const endedFiredRef = useRef(false)
  const lastReportRef = useRef(0)
  const onProgressRef = useRef(onProgress)
  const onEndedRef = useRef(onEnded)
  onProgressRef.current = onProgress
  onEndedRef.current = onEnded

  const [state, setState] = useState<NativePlayerState | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [upscale, setUpscale] = useState(false)
  const [upscaleWarn, setUpscaleWarn] = useState<string | null>(null)
  const [subWarn, setSubWarn] = useState<string | null>(null)
  const [muted, setMuted] = useState(false)
  const [volume, setVolume] = useState(100)
  const [fullscreen, setFullscreen] = useState(false)
  const [speed, setSpeed] = useState(1)
  const fullscreenRef = useRef(false)
  fullscreenRef.current = fullscreen

  const pausedRef = useRef(true)
  const loadedRef = useRef(false)
  const endedRef = useRef(false)
  const renderPendingRef = useRef(true)
  const wakeRenderRef = useRef<(() => void) | null>(null)
  const autoSubAttachedForUrlRef = useRef<string | null>(null)
  const pendingSubUrlRef = useRef<string | null>(null)

  const normalizedDirectSubtitles = useMemo(() => {
    if (!directSubtitles?.length) return []
    const out: { id: string; label: string; url: string }[] = []
    for (const s of directSubtitles) {
      const normalized = normalizeNativeSubtitleUrl(s.url)
      if (normalized) {
        out.push({ id: s.id, label: s.label, url: normalized })
      }
    }
    return out
  }, [directSubtitles])

  function requestFrameRender() {
    renderPendingRef.current = true
    const wake = wakeRenderRef.current
    if (wake) {
      wakeRenderRef.current = null
      wake()
    }
  }

  // Lifecycle: load, subscribe to state, keep any underlying HTML5 video silent,
  // and tear the native engine down on close.
  useEffect(() => {
    const p = window.zenkai?.player
    if (!p) {
      setError('Native player bridge is unavailable in this build.')
      return
    }
    let cancelled = false
    endedFiredRef.current = false
    autoSubAttachedForUrlRef.current = null
    pendingSubUrlRef.current = null
    setError(null)
    setSubWarn(null)
    lastReportRef.current = 0
    pausedRef.current = false
    loadedRef.current = false
    endedRef.current = false
    requestFrameRender()

    // Avoid double audio: the HTML5 player underneath must stay silent even if hls.js starts async.
    const silenceHtmlVideo = () => {
      document.querySelectorAll('video').forEach((v) => {
        try {
          if (!v.paused) v.pause()
        } catch {
          /* ignore */
        }
      })
    }
    silenceHtmlVideo()
    const onHtmlVideoPlay = (ev: Event) => {
      if (ev.target instanceof HTMLVideoElement) {
        try {
          ev.target.pause()
        } catch {
          /* ignore */
        }
      }
    }
    document.addEventListener('play', onHtmlVideoPlay, true)

    void window.zenkai?.settings?.get?.().then((s) => {
      if (!cancelled && typeof s?.aiUpscale === 'boolean') {
        setUpscale(s.aiUpscale)
      }
    }).catch(() => {})
    void (async () => {
      try {
        await p.load(source.url, source.referer, { startPosition })
        if (cancelled) return
        await p.play()
        requestFrameRender()
      } catch (e) {
        if (!cancelled) setError(String((e as Error)?.message ?? e))
      }
    })()
    const unsub = p.onState((s) => {
      if (cancelled) return
      const wasPaused = pausedRef.current
      const wasLoaded = loadedRef.current
      pausedRef.current = Boolean(s.paused)
      loadedRef.current = Boolean(s.loaded)
      endedRef.current = Boolean(s.ended)
      if ((wasPaused && !s.paused) || (!wasLoaded && s.loaded)) {
        requestFrameRender()
      }
      setState(s)
      if (typeof s.muted === 'boolean') setMuted(s.muted)
      if (typeof s.volume === 'number') setVolume(clampVolumePercent(s.volume))
      if (typeof s.fullscreen === 'boolean') setFullscreen(s.fullscreen)
      if (s.ended && !endedFiredRef.current) {
        endedFiredRef.current = true
        onEndedRef.current?.()
      }
    })
    return () => {
      cancelled = true
      document.removeEventListener('play', onHtmlVideoPlay, true)
      unsub?.()
      requestFrameRender()
      if (fullscreenRef.current) {
        void p.setFullscreen?.(false)
        if (document.fullscreenElement) {
          void document.exitFullscreen?.().catch(() => {})
        }
      }
      void p.close()
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source.url, source.referer])

  // Auto-attach default/pending external subtitle once libmpv reaches file-loaded.
  useEffect(() => {
    const p = window.zenkai?.player
    if (!p || !state?.loaded) return
    if (pendingSubUrlRef.current) {
      const pending = pendingSubUrlRef.current
      pendingSubUrlRef.current = null
      void p
        .addSubtitle(pending)
        .then(() => {
          setSubWarn(null)
          requestFrameRender()
        })
        .catch((e) => setSubWarn(String((e as Error)?.message ?? e)))
      return
    }
    if (
      normalizedDirectSubtitles.length > 0 &&
      autoSubAttachedForUrlRef.current !== source.url
    ) {
      autoSubAttachedForUrlRef.current = source.url
      if (state.subtitleTracks.length === 0) {
        const firstSub = normalizedDirectSubtitles[0]
        void p
          .addSubtitle(firstSub.url)
          .then(() => {
            setSubWarn(null)
            requestFrameRender()
          })
          .catch((e) => setSubWarn(String((e as Error)?.message ?? e)))
      }
    }
  }, [state?.loaded, state?.subtitleTracks.length, normalizedDirectSubtitles, source.url])

  // Frame loop: fetch raw RGBA and paint it. Halts when paused/ended until
  // resumed, seeked, or Zenkai Vision is toggled so paused video burns zero GPU/CPU.
  useEffect(() => {
    const canvas = canvasRef.current
    if (!canvas) return
    const ctx = canvas.getContext('2d')
    if (!ctx) return
    let alive = true
    let activeController: AbortController | null = null

    const waitUntilRenderNeeded = () =>
      new Promise<void>((resolve) => {
        if (!alive || renderPendingRef.current || (loadedRef.current && !pausedRef.current && !endedRef.current)) {
          resolve()
          return
        }
        wakeRenderRef.current = resolve
      })

    const draw = async () => {
      while (alive) {
        if (loadedRef.current && (pausedRef.current || endedRef.current) && !renderPendingRef.current) {
          await waitUntilRenderNeeded()
          if (!alive) return
        }
        renderPendingRef.current = false
        try {
          activeController = new AbortController()
          const res = await fetch(nativeFrameUrl(CANVAS_W, CANVAS_H), {
            signal: activeController.signal,
          })
          activeController = null
          if (!alive) return
          if (res.ok) {
            const frameWidthHeader = res.headers.get('x-zenkai-frame-w')
            const frameHeightHeader = res.headers.get('x-zenkai-frame-h')
            const buf = await res.arrayBuffer()
            if (!alive) return
            const dims = applyFrameDimensions(
              canvas,
              frameWidthHeader,
              frameHeightHeader,
              buf.byteLength,
            )
            if (dims) {
              ctx.putImageData(
                new ImageData(new Uint8ClampedArray(buf), dims.width, dims.height),
                0,
                0,
              )
            }
            if (loadedRef.current && (pausedRef.current || endedRef.current) && !renderPendingRef.current) {
              await waitUntilRenderNeeded()
            } else {
              await new Promise((r) => requestAnimationFrame(r))
            }
          } else {
            await new Promise((r) => setTimeout(r, 150))
          }
        } catch (err) {
          activeController = null
          if (!alive || (err instanceof DOMException && err.name === 'AbortError')) return
          await new Promise((r) => setTimeout(r, 200))
        }
      }
    }
    void draw()
    return () => {
      alive = false
      try {
        activeController?.abort()
      } catch {
        /* ignore */
      }
      requestFrameRender()
    }
  }, [])

  // Progress reporting (throttled to 1s steps, mirrors CinePlayer cadence).
  useEffect(() => {
    if (!state || !onProgressRef.current) return
    if (Math.abs(state.position - lastReportRef.current) >= 1) {
      lastReportRef.current = state.position
      onProgressRef.current(state.position, state.duration)
    }
  }, [state])

  // Keyboard shortcuts: Escape closes (or exits fullscreen first), Space/k play-pause,
  // f fullscreen, m mute, ArrowLeft/Right seek ±5s, ArrowUp/Down volume ±5%.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null
      if (target && (target.tagName === 'INPUT' || target.tagName === 'SELECT' || target.tagName === 'TEXTAREA')) {
        if (e.key !== 'Escape') return
      }
      if (e.key === 'Escape') {
        e.preventDefault()
        if (fullscreenRef.current) {
          void toggleFullscreen()
        } else {
          onClose()
        }
      } else if (e.key === ' ' || e.key === 'k' || e.key === 'K') {
        e.preventDefault()
        void togglePlay()
      } else if (e.key === 'f' || e.key === 'F') {
        e.preventDefault()
        void toggleFullscreen()
      } else if (e.key === 'm' || e.key === 'M') {
        e.preventDefault()
        void toggleMute()
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault()
        void seekTo(Math.max(0, (state?.position ?? 0) - 5))
      } else if (e.key === 'ArrowRight') {
        e.preventDefault()
        const maxSeek = state?.duration && state.duration > 0 ? state.duration : Infinity
        void seekTo(Math.min(maxSeek, (state?.position ?? 0) + 5))
      } else if (e.key === 'ArrowUp') {
        e.preventDefault()
        void changeVolume(volume + 5)
      } else if (e.key === 'ArrowDown') {
        e.preventDefault()
        void changeVolume(volume - 5)
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state, volume, muted, fullscreen])

  const p = window.zenkai?.player

  async function seekTo(targetSec: number) {
    if (!p || !Number.isFinite(targetSec)) return
    try {
      await p.seek(Math.max(0, targetSec))
      requestFrameRender()
    } catch {
      /* ignore */
    }
  }

  async function togglePlay() {
    if (!p || !state) return
    try {
      if (state.paused) {
        await p.play()
        pausedRef.current = false
        requestFrameRender()
      } else {
        await p.pause()
      }
    } catch (e) {
      setError(String((e as Error)?.message ?? e))
    }
  }

  async function toggleMute() {
    if (!p) return
    const next = !muted
    setMuted(next)
    try {
      await p.setMuted(next)
    } catch {
      /* ignore */
    }
  }

  async function changeVolume(nextRaw: number) {
    const next = clampVolumePercent(nextRaw)
    setVolume(next)
    if (!p) return
    try {
      if (muted && next > 0) {
        setMuted(false)
        await p.setMuted(false)
      }
      await p.setVolume?.(next)
    } catch {
      /* ignore */
    }
  }

  async function toggleFullscreen() {
    const next = !fullscreenRef.current
    setFullscreen(next)
    try {
      if (p?.setFullscreen) {
        const res = await p.setFullscreen(next)
        if (typeof res?.fullscreen === 'boolean') {
          setFullscreen(res.fullscreen)
        }
      } else if (next) {
        await document.documentElement.requestFullscreen?.()
      } else if (document.fullscreenElement) {
        await document.exitFullscreen?.()
      }
    } catch {
      /* ignore */
    }
  }

  async function changeSpeed(next: number) {
    if (!p) return
    setSpeed(next)
    try {
      await p.setSpeed(next)
    } catch {
      /* ignore */
    }
  }

  async function toggleUpscale() {
    if (!p) return
    const next = !upscale
    try {
      const res = await p.setUpscale(next)
      setUpscale(res.aiUpscale)
      setUpscaleWarn(res.aiUpscale && !res.gpuInitialized ? 'GPU unavailable — enhancement off' : null)
      requestFrameRender()
    } catch (e) {
      setUpscaleWarn(String((e as Error)?.message ?? e))
    }
  }

  async function selectTrack(kind: 'audio' | 'sub', pref: string) {
    if (!p) return
    try {
      await p.selectTrack(kind, pref)
      requestFrameRender()
    } catch {
      /* ignore */
    }
  }

  async function attachExternalSubtitle(url: string) {
    if (!p) return
    const normalized = normalizeNativeSubtitleUrl(url)
    if (!normalized) {
      setSubWarn('External subtitle URL is unsupported by native player')
      return
    }
    if (!loadedRef.current) {
      pendingSubUrlRef.current = normalized
      setSubWarn(null)
      return
    }
    try {
      await p.addSubtitle(normalized)
      setSubWarn(null)
      requestFrameRender()
    } catch (e) {
      setSubWarn(String((e as Error)?.message ?? e))
    }
  }

  async function replay() {
    if (!p) return
    endedFiredRef.current = false
    autoSubAttachedForUrlRef.current = null
    setError(null)
    setSubWarn(null)
    pausedRef.current = false
    endedRef.current = false
    requestFrameRender()
    try {
      await p.load(source.url, source.referer, { startPosition: 0 })
      await p.play()
      requestFrameRender()
    } catch (e) {
      setError(String((e as Error)?.message ?? e))
    }
  }

  const pos = state?.position ?? 0
  const dur = state?.duration ?? 0
  const overlayStatus = nativePlayerOverlayStatus(error, state)

  return (
    <div className="fixed inset-0 z-[100] flex flex-col bg-black/95 backdrop-blur-sm" data-native-player-overlay>
      <div className="flex items-center justify-between gap-4 px-4 py-3 text-white">
        <div className="min-w-0">
          <div className="truncate text-sm font-semibold">{title || 'Native player'}</div>
          {subtitle && <div className="truncate text-xs text-white/60">{subtitle}</div>}
        </div>
        <button
          type="button"
          onClick={onClose}
          className="rounded-lg bg-white/10 px-3 py-1.5 text-sm hover:bg-white/20"
          aria-label="Close native player"
        >
          Close
        </button>
      </div>

      <div className="relative flex min-h-0 flex-1 items-center justify-center px-4">
        <canvas
          ref={canvasRef}
          width={CANVAS_W}
          height={CANVAS_H}
          onDoubleClick={() => void toggleFullscreen()}
          data-native-player
          className="max-h-full max-w-full rounded-xl bg-black object-contain"
          aria-label={title ? `${title} native video` : 'Native video'}
        />
        {overlayStatus === 'error' && (
          <div
            data-native-player-error
            className="absolute inset-x-8 top-1/2 mx-auto flex max-w-md -translate-y-1/2 flex-col items-center gap-3 rounded-xl bg-red-950/90 p-4 text-center text-sm text-red-100"
          >
            <span>{error || state?.error || 'Playback did not start. The stream URL may be unsupported by the native player.'}</span>
            <button
              type="button"
              onClick={() => void replay()}
              data-native-player-retry
              className="rounded-lg bg-white/15 px-4 py-1.5 text-sm font-medium text-white hover:bg-white/25"
            >
              Retry
            </button>
          </div>
        )}
        {overlayStatus === 'ended' && (
          <div
            data-native-player-ended
            className="absolute inset-x-8 top-1/2 mx-auto flex max-w-sm -translate-y-1/2 flex-col items-center gap-3 rounded-xl bg-black/85 p-5 text-center text-sm text-white ring-1 ring-white/15"
          >
            <span>Playback finished</span>
            <button
              type="button"
              onClick={() => void replay()}
              data-native-player-replay
              className="rounded-lg bg-white/15 px-4 py-1.5 text-sm font-medium text-white hover:bg-white/25"
            >
              Replay
            </button>
          </div>
        )}
        {state?.buffering && (
          <div className="absolute bottom-4 left-1/2 -translate-x-1/2 rounded-full bg-black/70 px-3 py-1 text-xs text-white/80">
            Buffering…
          </div>
        )}
      </div>

      <div className="flex flex-wrap items-center gap-3 px-4 py-3 text-white">
        <button
          type="button"
          onClick={() => void togglePlay()}
          data-native-player-toggle
          className="rounded-lg bg-white/10 px-4 py-1.5 text-sm hover:bg-white/20"
          aria-label={state?.paused ? 'Play' : 'Pause'}
        >
          {state?.paused ? 'Play' : 'Pause'}
        </button>
        <span className="min-w-[90px] text-xs tabular-nums text-white/70">
          {fmtTime(pos)} / {fmtTime(dur)}
        </span>
        <input
          type="range"
          min={0}
          max={Math.max(dur, 0.1)}
          step={0.5}
          value={Math.min(pos, dur || 0.1)}
          onChange={(e) => void seekTo(Number(e.target.value))}
          data-native-player-seek
          className="h-1 min-w-[160px] flex-1 accent-white"
          aria-label="Seek"
        />
        <button
          type="button"
          onClick={() => void toggleMute()}
          data-native-player-mute
          className="rounded-lg bg-white/10 px-3 py-1.5 text-sm hover:bg-white/20"
          aria-label={muted ? 'Unmute' : 'Mute'}
        >
          {muted ? 'Unmute' : 'Mute'}
        </button>
        <div className="flex items-center gap-2">
          <input
            type="range"
            min={0}
            max={100}
            step={1}
            value={muted ? 0 : volume}
            onChange={(e) => void changeVolume(Number(e.target.value))}
            data-native-player-volume
            className="h-1 w-20 accent-white"
            aria-label="Volume"
          />
          <span className="w-8 text-xs tabular-nums text-white/70">{muted ? 0 : volume}%</span>
        </div>
        <button
          type="button"
          onClick={() => void toggleFullscreen()}
          data-native-player-fullscreen
          className="rounded-lg bg-white/10 px-3 py-1.5 text-sm hover:bg-white/20"
          aria-pressed={fullscreen}
          aria-label={fullscreen ? 'Exit fullscreen' : 'Fullscreen'}
        >
          {fullscreen ? 'Exit Fullscreen' : 'Fullscreen'}
        </button>
        <select
          value={speed}
          onChange={(e) => void changeSpeed(Number(e.target.value))}
          className="rounded-lg bg-white/10 px-2 py-1.5 text-sm"
          aria-label="Playback speed"
        >
          {SPEEDS.map((s) => (
            <option key={s} value={s} className="text-black">
              {s}×
            </option>
          ))}
        </select>
        {state && state.audioTracks.length > 0 && (
          <select
            value={String(state.audioTracks.find((t) => t.selected)?.id ?? '')}
            onChange={(e) => {
              const t = state.audioTracks.find((x) => String(x.id) === e.target.value)
              if (t) void selectTrack('audio', String(t.id))
            }}
            className="max-w-[180px] rounded-lg bg-white/10 px-2 py-1.5 text-sm"
            aria-label="Audio track"
          >
            {state.audioTracks.map((t) => (
              <option key={t.id} value={String(t.id)} className="text-black">
                {trackLabel(t, 'audio')}
              </option>
            ))}
          </select>
        )}
        {(state?.subtitleTracks?.length ?? 0) > 0 && (
          <select
            value={String(state?.subtitleTracks.find((t) => t.selected)?.id ?? 'off')}
            onChange={(e) => {
              if (e.target.value === 'off') void selectTrack('sub', 'Off')
              else {
                const t = state?.subtitleTracks.find((x) => String(x.id) === e.target.value)
                if (t) void selectTrack('sub', String(t.id))
              }
            }}
            className="max-w-[180px] rounded-lg bg-white/10 px-2 py-1.5 text-sm"
            aria-label="Subtitle track"
          >
            <option value="off" className="text-black">
              Subtitles off
            </option>
            {state?.subtitleTracks.map((t) => (
              <option key={t.id} value={String(t.id)} className="text-black">
                {trackLabel(t, 'sub')}
              </option>
            ))}
          </select>
        )}
        {normalizedDirectSubtitles.length > 0 && (
          <select
            value=""
            onChange={(e) => {
              const s = normalizedDirectSubtitles.find((x) => x.id === e.target.value)
              if (s) void attachExternalSubtitle(s.url)
            }}
            className="max-w-[200px] rounded-lg bg-white/10 px-2 py-1.5 text-sm"
            aria-label="External subtitles"
          >
            <option value="" className="text-black">
              Load subtitles…
            </option>
            {normalizedDirectSubtitles.map((s) => (
              <option key={s.id} value={s.id} className="text-black">
                {s.label}
              </option>
            ))}
          </select>
        )}
        <button
          type="button"
          onClick={() => void toggleUpscale()}
          data-native-player-upscale
          className={`rounded-lg px-3 py-1.5 text-sm ${
            upscale ? 'bg-emerald-500/80 hover:bg-emerald-500' : 'bg-white/10 hover:bg-white/20'
          }`}
          aria-pressed={upscale}
          aria-label="Toggle Zenkai Vision enhancement"
        >
          Zenkai Vision
        </button>
        {upscaleWarn && <span className="text-xs text-amber-300">{upscaleWarn}</span>}
        {subWarn && <span className="text-xs text-sky-300" data-native-player-sub-warn>{subWarn}</span>}
        {state?.hwdec && (
          <span className="ml-auto text-xs text-white/40" title="Active hardware decoder">
            {state.hwdec}
          </span>
        )}
      </div>
    </div>
  )
}
