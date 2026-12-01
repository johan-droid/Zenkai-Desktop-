export interface AudioTrackIdentity {
  label: string
  lang: string
}

/**
 * Resolve a previously chosen rendition against a refreshed HLS track list.
 * Track indexes are intentionally ignored: HLS can reorder/rebuild its list.
 * Prefer an exact language+label pair, then label, then language.
 */
export function findPinnedAudioTrack<T extends AudioTrackIdentity>(
  tracks: T[],
  preferred: AudioTrackIdentity | null | undefined,
): T | null {
  if (!preferred || tracks.length === 0) return null

  const lang = preferred.lang.trim().toLowerCase()
  const label = preferred.label.trim().toLowerCase()

  return (
    tracks.find((track) =>
      track.lang.trim().toLowerCase() === lang &&
      track.label.trim().toLowerCase() === label
    ) ??
    (label ? tracks.find((track) => track.label.trim().toLowerCase() === label) : undefined) ??
    (lang ? tracks.find((track) => track.lang.trim().toLowerCase() === lang) : undefined) ??
    null
  )
}
