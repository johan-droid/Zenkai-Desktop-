import type { MovieItem } from '../services/movies'

export type ReleaseFilter = 'all' | 'released' | 'upcoming'

const ISO_DATE_RE = /^\d{4}-\d{2}-\d{2}$/

/** Formats a Date into local calendar YYYY-MM-DD so timezone boundaries follow the user's local day. */
export function toLocalIsoDate(now: Date = new Date()): string {
  const y = now.getFullYear()
  const m = String(now.getMonth() + 1).padStart(2, '0')
  const d = String(now.getDate()).padStart(2, '0')
  return `${y}-${m}-${d}`
}

/** Validates both YYYY-MM-DD syntax and real calendar bounds (rejects e.g. 2026-02-30). */
export function isValidIsoDate(value: string | null | undefined): value is string {
  if (!value || !ISO_DATE_RE.test(value)) return false
  const [y, m, d] = value.split('-').map(Number)
  const check = new Date(Date.UTC(y, m - 1, d))
  return (
    check.getUTCFullYear() === y &&
    check.getUTCMonth() === m - 1 &&
    check.getUTCDate() === d
  )
}

/**
 * Returns true only when `item.releaseDate` is a valid YYYY-MM-DD strictly after today's local date.
 * Missing or invalid release dates return false so incomplete metadata is never hidden from shelves.
 */
export function isUnreleasedMovie(
  item: Pick<MovieItem, 'releaseDate'>,
  now: Date = new Date(),
): boolean {
  const date = item.releaseDate
  if (!isValidIsoDate(date)) return false
  return date > toLocalIsoDate(now)
}

/** Filters a list of movies/series according to release state without mutating the input array. */
export function filterMoviesByRelease<T extends Pick<MovieItem, 'releaseDate'>>(
  items: T[] | null | undefined,
  mode: ReleaseFilter,
  now: Date = new Date(),
): T[] | undefined {
  if (!items) return undefined
  if (mode === 'all') return items
  if (mode === 'upcoming') return items.filter((item) => isUnreleasedMovie(item, now))
  return items.filter((item) => !isUnreleasedMovie(item, now))
}

/**
 * Distinguishes "no matching results at all" from "no matching results on the
 * currently loaded pages while more pages remain to be fetched".
 */
export function getBrowseEmptyMessage(opts: {
  searching: boolean
  urlQuery: string
  release: ReleaseFilter
  loadedCount: number
  hasMorePages: boolean
}): string {
  if (opts.loadedCount > 0 && opts.hasMorePages) {
    const label = opts.release === 'upcoming' ? 'upcoming' : opts.release === 'released' ? 'released' : 'matching'
    return `No ${label} titles on the loaded pages yet — click Load more to check additional pages.`
  }
  if (opts.searching) {
    return `Nothing found for “${opts.urlQuery}”.`
  }
  if (opts.release === 'upcoming') {
    return 'No upcoming titles match these filters.'
  }
  return 'Nothing matches these filters.'
}
