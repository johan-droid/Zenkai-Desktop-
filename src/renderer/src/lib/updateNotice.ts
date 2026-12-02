import type { IpcEvents } from '../../../shared/ipc-contract'

export type UpdateStatus = IpcEvents['updater:status']

const DISMISSAL_KEY = 'zenkai.update.dismissedVersion'

/**
 * The status payloads the popup renders. Checking/verifying/idle have no user-facing
 * content; rendering them used to leave an empty card on screen.
 */
export function isUpdateNoticeVisible(status: UpdateStatus): boolean {
  return (
    status.status === 'available' ||
    status.status === 'downloading' ||
    status.status === 'downloaded' ||
    status.status === 'error'
  )
}

/**
 * Whether the popup should be shown for this status, honouring a per-version
 * dismissal. Progress, downloaded and error states are never suppressed by a
 * dismissal: the user either initiated them or must learn about the failure.
 */
export function shouldShowUpdateNotice(
  status: UpdateStatus,
  dismissedVersion: string | null,
): boolean {
  if (!isUpdateNoticeVisible(status)) return false
  if (status.status === 'available') {
    return !status.version || status.version !== dismissedVersion
  }
  return true
}

export function readDismissedVersion(storage: Pick<Storage, 'getItem'>): string | null {
  try {
    return storage.getItem(DISMISSAL_KEY)
  } catch {
    return null
  }
}

export function persistDismissedVersion(
  version: string | null,
  storage: Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>,
): void {
  try {
    if (version) {
      storage.setItem(DISMISSAL_KEY, version)
    } else {
      storage.removeItem(DISMISSAL_KEY)
    }
  } catch {
    // storage unavailable (private mode) — dismissal is then session-only
  }
}

/** Condenses release notes markdown into a short "What's new" summary line list. */
export function summarizeReleaseNotes(notes: string | undefined, maxLines = 3): string[] {
  if (!notes) return []
  return notes
    .split('\n')
    .map((line) => line.replace(/^[-*#\s]+/, '').trim())
    .filter((line) => line.length > 0 && !/^(what'?s changed|changelog)/i.test(line))
    .slice(0, maxLines)
}

/** Formats an ISO release date for display; returns null when unparseable. */
export function formatReleaseDate(iso: string | undefined): string | null {
  if (!iso) return null
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return null
  return date.toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' })
}
