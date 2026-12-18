/**
 * Native libmpv player bridge helpers (Rust desktop app only).
 *
 * The Rust zenkai-ui webview injects `window.zenkai.player.*` backed by a real
 * MpvEngine: audio plays through mpv's own output, video frames are served as
 * raw RGBA over the binary `zenkai-app://localhost/__player-frame` endpoint.
 * The Electron app does not inject this namespace, so every helper degrades
 * gracefully and callers keep the CinePlayer (HTML5/hls.js) path.
 */

export interface NativePlayerTrack {
  id: number
  title?: string | null
  lang?: string | null
  codec?: string | null
  selected?: boolean
}

export interface NativePlayerState {
  loaded: boolean
  paused: boolean
  ended: boolean
  error?: string | null
  position: number
  duration: number
  buffering: boolean
  muted?: boolean
  volume?: number
  fullscreen?: boolean
  hwdec: string | null
  audioTracks: NativePlayerTrack[]
  subtitleTracks: NativePlayerTrack[]
  videoTracks: NativePlayerTrack[]
}

/** Clamps a volume percentage to the 0–100 UI slider range. */
export function clampVolumePercent(vol: number): number {
  if (!Number.isFinite(vol)) return 100
  return Math.max(0, Math.min(100, Math.round(vol)))
}

export const NATIVE_FRAME_REQUEST_W = 1280
export const NATIVE_FRAME_REQUEST_H = 720

export interface FrameCanvasTarget {
  width: number
  height: number
}

/**
 * Keeps the backing canvas dimensions in lockstep with the actual decoded or
 * upscaled RGBA frame headers (`x-zenkai-frame-w` / `x-zenkai-frame-h`) while
 * validating that the byte buffer matches `width * height * 4`.
 */
export function applyFrameDimensions(
  canvas: FrameCanvasTarget,
  frameWidthHeader: string | null | undefined,
  frameHeightHeader: string | null | undefined,
  byteLength: number,
): { width: number; height: number } | null {
  const parsedW = Number(frameWidthHeader)
  const parsedH = Number(frameHeightHeader)
  const w = Number.isInteger(parsedW) && parsedW > 0 ? parsedW : canvas.width
  const h = Number.isInteger(parsedH) && parsedH > 0 ? parsedH : canvas.height
  if (w <= 0 || h <= 0 || byteLength !== w * h * 4) {
    return null
  }
  if (canvas.width !== w) canvas.width = w
  if (canvas.height !== h) canvas.height = h
  return { width: w, height: h }
}

/** Distinguishes normal EOF (`ended`) from genuine startup/decode failures. */
export function nativePlayerOverlayStatus(
  error: string | null,
  state: Pick<NativePlayerState, 'loaded' | 'buffering' | 'ended' | 'error'> | null,
): 'error' | 'ended' | null {
  if (error || state?.error) return 'error'
  if (!state) return null
  if (state.ended) return 'ended'
  if (!state.loaded && !state.buffering) return 'error'
  return null
}

export interface NativePlayableSource {
  url: string
  referer?: string
  audioTracks?: NativePlayerTrack[]
  subtitleTracks?: NativePlayerTrack[]
}

export function isNativePlayerAvailable(): boolean {
  return (
    typeof window !== 'undefined' &&
    !!window.zenkai &&
    typeof window.zenkai.player?.load === 'function' &&
    typeof window.zenkai.player?.state === 'function'
  )
}

/** Base URL for relative wrapper resolution when no document location exists. */
const URL_BASE = (typeof location !== 'undefined' && location.href) || 'https://zenkai.local/'
const DEFAULT_PROXY_ORIGIN = 'https://zenkaii.pages.dev'

function isProxyBoundHostOrUrl(rawUrl: string): boolean {
  const lower = rawUrl.toLowerCase()
  return (
    lower.includes('ravok.buzz') ||
    lower.includes('as-cdn') ||
    lower.includes('parse-flixcloud') ||
    lower.includes('flixcloud') ||
    lower.includes('bcdnxw')
  )
}

function toAbsoluteProxyUrl(curr: string): string | null {
  if (/^https:\/\//i.test(curr)) return curr
  if (curr.startsWith('zenkai-app://localhost/__proxy?')) {
    return `${DEFAULT_PROXY_ORIGIN}/proxy?${curr.slice('zenkai-app://localhost/__proxy?'.length)}`
  }
  if (curr.startsWith('/proxy?')) {
    return `${DEFAULT_PROXY_ORIGIN}${curr}`
  }
  return null
}

/** Binary RGBA frame endpoint served by the Rust webview. */
export function nativeFrameUrl(width: number, height: number): string {
  return `zenkai-app://localhost/__player-frame?width=${width}&height=${height}`
}

/**
 * Extract a direct playback target for the native player.
 *
 * Accepts plain https:// URLs and absolute local file paths, and unwraps
 * generic proxy wrappers (e.g. "/proxy?url=...&referer=...") so mpv can stream
 * direct CDNs without proxying. Preserves proxy URLs when targeting IP-bound
 * or header-bound hosts (ACDN / FlixCloud / bcdnxw) or `/api/stream` endpoints.
 * Returns null when the input is not usable natively (page embeds, http://).
 */
export function nativePlayableSource(streamUrl?: string | null): NativePlayableSource | null {
  if (!streamUrl || typeof streamUrl !== 'string') return null
  let curr = streamUrl.trim()
  if (!curr) return null
  let referer: string | undefined
  for (let i = 0; i < 5; i++) {
    try {
      const parsed = new URL(curr, URL_BASE)
      if (parsed.pathname.startsWith('/api/stream')) {
        if (/^https:\/\//i.test(curr)) return { url: curr, referer }
        return { url: `${DEFAULT_PROXY_ORIGIN}${parsed.pathname}${parsed.search}`, referer }
      }
      const ref = parsed.searchParams.get('referer')
      if (ref && !referer) referer = ref
      const inner = parsed.searchParams.get('url')
      if (!inner) break
      if (isProxyBoundHostOrUrl(inner) || isProxyBoundHostOrUrl(curr)) {
        const preserved = toAbsoluteProxyUrl(curr)
        if (preserved) return { url: preserved, referer: referer ?? `${DEFAULT_PROXY_ORIGIN}/` }
        break
      }
      curr = inner
    } catch {
      break
    }
  }
  if (/^https:\/\//i.test(curr)) return { url: curr, referer }
  // Local absolute paths (posix or windows drive) are accepted by the bridge.
  // Reject web-relative `/proxy?...` or `/api/...` paths that are not local files.
  if (curr.startsWith('/proxy?') || curr.startsWith('/api/')) return null
  const isLocalPath = curr.startsWith('/') || /^[a-zA-Z]:[\\/]/.test(curr)
  if (!isLocalPath) return null
  return { url: curr }
}

/**
 * Normalizes an external subtitle URL or local path for `libmpv` (`sub-add`).
 * Unwraps `/proxy?url=...` and `zenkai-app://localhost/__proxy?url=...` wrappers
 * so libmpv fetches the upstream HTTPS subtitle URL directly (or keeps
 * absolute proxy URL when targeting proxy-bound hosts). Rejects un-resolvable
 * web-relative `/proxy?...` or `http://` URLs.
 */
export function normalizeNativeSubtitleUrl(rawUrl?: string | null): string | null {
  if (!rawUrl || typeof rawUrl !== 'string') return null
  let curr = rawUrl.trim()
  if (!curr) return null
  for (let i = 0; i < 5; i++) {
    try {
      const parsed = new URL(curr, URL_BASE)
      const inner = parsed.searchParams.get('url')
      if (!inner) break
      if (isProxyBoundHostOrUrl(inner) || isProxyBoundHostOrUrl(curr)) {
        return toAbsoluteProxyUrl(curr)
      }
      curr = inner
    } catch {
      break
    }
  }
  if (/^https:\/\//i.test(curr)) return curr
  if (curr.startsWith('/proxy?') || curr.startsWith('/api/') || curr.startsWith('zenkai-app://')) {
    return null
  }
  const isLocalPath = curr.startsWith('/') || /^[a-zA-Z]:[\\/]/.test(curr)
  return isLocalPath ? curr : null
}

/** Human label for a track list entry (mirrors MpvEngine TrackInfo::display_label). */
export function trackLabel(t: NativePlayerTrack, kind: 'audio' | 'sub'): string {
  const parts = [t.title, t.lang, t.codec].filter(Boolean).map(String)
  const label = parts.join(' · ') || `${kind === 'audio' ? 'Audio' : 'Subtitle'} #${t.id}`
  return t.selected ? `● ${label}` : label
}
