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
  position: number
  duration: number
  buffering: boolean
  hwdec: string | null
  audioTracks: NativePlayerTrack[]
  subtitleTracks: NativePlayerTrack[]
  videoTracks: NativePlayerTrack[]
}

export interface NativePlayableSource {
  url: string
  referer?: string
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

/** Binary RGBA frame endpoint served by the Rust webview. */
export function nativeFrameUrl(width: number, height: number): string {
  return `zenkai-app://localhost/__player-frame?width=${width}&height=${height}`
}

/**
 * Extract a direct playback target for the native player.
 *
 * Accepts plain https:// URLs and absolute local file paths, and unwraps the
 * app's proxy wrappers (e.g. "/proxy?url=...&referer=...") because mpv must
 * stream the origin URL itself (it does not go through the webview proxy).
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
      const ref = parsed.searchParams.get('referer')
      if (ref && !referer) referer = ref
      const inner = parsed.searchParams.get('url')
      if (!inner) break
      curr = inner
    } catch {
      break
    }
  }
  if (/^https:\/\//i.test(curr)) return { url: curr, referer }
  // Local absolute paths (posix or windows drive) are accepted by the bridge.
  const isLocalPath = curr.startsWith('/') || /^[a-zA-Z]:[\\/]/.test(curr)
  if (!isLocalPath) return null
  return { url: curr }
}

/** Human label for a track list entry (mirrors MpvEngine TrackInfo::display_label). */
export function trackLabel(t: NativePlayerTrack, kind: 'audio' | 'sub'): string {
  const parts = [t.title, t.lang, t.codec].filter(Boolean).map(String)
  const label = parts.join(' · ') || `${kind === 'audio' ? 'Audio' : 'Subtitle'} #${t.id}`
  return t.selected ? `● ${label}` : label
}
