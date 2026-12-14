export type WatchOrderMode = 'recommended' | 'release' | 'chronological'

export interface WatchOrderNode {
  id: number
  title: string
  relation: 'CURRENT' | 'PREQUEL' | 'SEQUEL' | 'SIDE_STORY' | 'SPIN_OFF' | 'SUMMARY' | 'OTHER'
  format?: string | null
  seasonYear?: number | null
  isCurrent: boolean
  optional: boolean
}

export interface WatchOrderMediaInput {
  id: number
  title: { english?: string | null; romaji?: string | null; native?: string | null }
  format?: string | null
  seasonYear?: number | null
  relations?: {
    edges?: Array<{
      relationType: string
      node: {
        id: number
        type?: string
        format?: string | null
        seasonYear?: number | null
        title?: { english?: string | null; romaji?: string | null; native?: string | null }
      }
    }>
  }
}

const RELEVANT_RELATIONS = new Set(['PREQUEL', 'SEQUEL', 'SIDE_STORY', 'SPIN_OFF', 'SUMMARY'])
const MAINLINE_FORMATS = new Set(['TV', 'TV_SHORT', 'MOVIE', 'ONA'])

function pickTitle(t?: { english?: string | null; romaji?: string | null; native?: string | null }): string {
  return t?.english || t?.romaji || t?.native || 'Untitled'
}

function normalizeRelation(rel: string): WatchOrderNode['relation'] {
  if (rel === 'PREQUEL' || rel === 'SEQUEL' || rel === 'SIDE_STORY' || rel === 'SPIN_OFF' || rel === 'SUMMARY') {
    return rel
  }
  return 'OTHER'
}

/**
 * Builds a deduplicated, cycle-safe watch order from AniList relations.
 * Distinguishes release order, chronological order, and recommended order,
 * falling back safely to current + relation order when dates/relations are incomplete.
 */
export function buildWatchOrder(
  media: WatchOrderMediaInput | null | undefined,
  mode: WatchOrderMode = 'recommended',
): WatchOrderNode[] {
  if (!media) return []

  const seen = new Set<number>([media.id])
  const current: WatchOrderNode = {
    id: media.id,
    title: pickTitle(media.title),
    relation: 'CURRENT',
    format: media.format ?? null,
    seasonYear: media.seasonYear ?? null,
    isCurrent: true,
    optional: false,
  }

  const related: WatchOrderNode[] = []
  for (const edge of media.relations?.edges ?? []) {
    if (!edge?.node || (edge.node.type && edge.node.type !== 'ANIME')) continue
    if (!RELEVANT_RELATIONS.has(edge.relationType)) continue
    if (seen.has(edge.node.id)) continue
    seen.add(edge.node.id)
    const rel = normalizeRelation(edge.relationType)
    const fmt = edge.node.format ?? null
    related.push({
      id: edge.node.id,
      title: pickTitle(edge.node.title),
      relation: rel,
      format: fmt,
      seasonYear: edge.node.seasonYear ?? null,
      isCurrent: false,
      optional: rel === 'SUMMARY' || rel === 'SIDE_STORY' || rel === 'SPIN_OFF' || (fmt ? !MAINLINE_FORMATS.has(fmt) : false),
    })
  }

  if (mode === 'release') {
    const all = [current, ...related]
    return all.sort((a, b) => {
      const ya = a.seasonYear ?? Number.MAX_SAFE_INTEGER
      const yb = b.seasonYear ?? Number.MAX_SAFE_INTEGER
      if (ya !== yb) return ya - yb
      if (a.isCurrent !== b.isCurrent) return a.relation === 'PREQUEL' ? -1 : b.relation === 'PREQUEL' ? 1 : 0
      return 0
    })
  }

  if (mode === 'chronological') {
    const prequels = related.filter((n) => n.relation === 'PREQUEL').sort((a, b) => (a.seasonYear ?? 0) - (b.seasonYear ?? 0))
    const sequels = related.filter((n) => n.relation === 'SEQUEL').sort((a, b) => (a.seasonYear ?? Number.MAX_SAFE_INTEGER) - (b.seasonYear ?? Number.MAX_SAFE_INTEGER))
    const side = related.filter((n) => n.relation !== 'PREQUEL' && n.relation !== 'SEQUEL')
    // Place side-stories/spin-offs after sequels unless they have an earlier seasonYear than sequels
    return [...prequels, current, ...sequels, ...side]
  }

  // recommended: main-line prequel -> current -> mainline sequel, then optional side/summary entries
  const prequels = related.filter((n) => n.relation === 'PREQUEL')
  const mainSequels = related.filter((n) => n.relation === 'SEQUEL' && !n.optional)
  const other = related.filter((n) => n.relation !== 'PREQUEL' && !(n.relation === 'SEQUEL' && !n.optional))
  return [...prequels, current, ...mainSequels, ...other]
}

export function getNextSeasonCandidate(
  media: WatchOrderMediaInput | null | undefined,
  mode: WatchOrderMode = 'recommended',
): WatchOrderNode | null {
  const order = buildWatchOrder(media, mode)
  const idx = order.findIndex((n) => n.isCurrent)
  if (idx < 0 || idx + 1 >= order.length) return null
  return order[idx + 1]
}
