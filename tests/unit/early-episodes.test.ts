import { afterEach, describe, expect, it, vi } from 'vitest'

afterEach(() => vi.useRealTimers())
import { episodeCounts, anilistEpisodes } from '../../src/renderer/src/lib/episodes'

describe('Episode Counts & Early Leaks Engine', () => {
  it('correctly handles regular airing series', () => {
    const regular = episodeCounts({
      format: 'TV',
      status: 'RELEASING',
      episodes: 24,
      nextAiringEpisode: { episode: 12 },
    })
    expect(regular.available).toBe(11)
    expect(regular.total).toBe(24)
  })

  it('correctly handles completed series', () => {
    const finished = episodeCounts({
      format: 'TV',
      status: 'FINISHED',
      episodes: 12,
      nextAiringEpisode: null,
    })
    expect(finished.available).toBe(12)
    expect(finished.total).toBe(12)
  })

  it('correctly handles movies', () => {
    const movieReleased = episodeCounts({
      format: 'MOVIE',
      status: 'FINISHED',
      episodes: 1,
      nextAiringEpisode: null,
    })
    expect(movieReleased.available).toBe(1)
    expect(movieReleased.total).toBe(1)

    const movieUnreleased = episodeCounts({
      format: 'MOVIE',
      status: 'NOT_YET_RELEASED',
      episodes: 1,
      nextAiringEpisode: null,
    })
    expect(movieUnreleased.available).toBe(0)
    expect(movieUnreleased.total).toBe(1)
  })

  it('applies the early release override before expiry and reverts after expiry', () => {
    // 195604 = Black Clover Season 2, early episode 9 override until 2026-11-30.
    vi.useFakeTimers()
    vi.setSystemTime(new Date(2026, 10, 29, 12, 0, 0))

    const beforeExpiry = episodeCounts({
      id: 195604,
      format: 'TV',
      status: 'RELEASING',
      episodes: 12,
      nextAiringEpisode: { episode: 8 }, // AniList thinks episode 7 aired
    })
    expect(beforeExpiry.available).toBe(9)
    expect(beforeExpiry.total).toBe(12)

    vi.setSystemTime(new Date(2026, 10, 30, 12, 0, 0))
    const afterExpiry = episodeCounts({
      id: 195604,
      format: 'TV',
      status: 'RELEASING',
      episodes: 12,
      nextAiringEpisode: { episode: 8 },
    })
    expect(afterExpiry.available).toBe(7)
    expect(afterExpiry.total).toBe(12)
  })

  it('parses AniList streaming episode title strings correctly', () => {
    const list = anilistEpisodes([
      { title: 'Episode 1 - The Chosen Path', thumbnail: 'https://example.com/ep1.jpg' },
      { title: 'Ep 2: The Next Horizon', thumbnail: 'https://example.com/ep2.jpg' },
      { title: 'NonMatchingTitle', thumbnail: 'https://example.com/ep3.jpg' },
    ])

    expect(list).toHaveLength(2)
    expect(list[0]).toEqual({
      n: 1,
      name: 'The Chosen Path',
      overview: null,
      image: 'https://example.com/ep1.jpg',
      runtime: null,
      air: null,
    })
    expect(list[1]).toEqual({
      n: 2,
      name: 'The Next Horizon',
      overview: null,
      image: 'https://example.com/ep2.jpg',
      runtime: null,
      air: null,
    })
  })
})
