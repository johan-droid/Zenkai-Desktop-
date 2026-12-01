import { describe, expect, it } from 'vitest'
import { findPinnedAudioTrack } from '../../src/renderer/src/lib/audioTrackPreference'

const list = [
  { i: 0, label: 'English', lang: 'en' },
  { i: 1, label: 'Japanese', lang: 'ja' },
  { i: 2, label: 'Hindi', lang: 'hi' },
]

describe('manual HLS audio-track preference', () => {
  it('matches the selected language and label after HLS changes track indexes', () => {
    const refreshed = [
      { i: 0, label: 'Japanese', lang: 'ja' },
      { i: 1, label: 'Hindi', lang: 'hi' },
      { i: 2, label: 'English', lang: 'en' },
    ]

    expect(findPinnedAudioTrack(refreshed, list[0])).toEqual(refreshed[2])
  })

  it('prefers an exact language and label match over a label-only collision', () => {
    const refreshed = [
      { i: 0, label: 'Commentary', lang: 'en' },
      { i: 1, label: 'Commentary', lang: 'ja' },
    ]

    expect(findPinnedAudioTrack(refreshed, { label: 'Commentary', lang: 'ja' })).toBe(refreshed[1])
  })

  it('falls back to a matching label when provider language metadata changes', () => {
    const refreshed = [{ i: 0, label: 'Hindi', lang: 'hin' }]

    expect(findPinnedAudioTrack(refreshed, { label: 'Hindi', lang: 'hi' })).toBe(refreshed[0])
  })

  it('falls back to a matching language when the provider renames its label', () => {
    const refreshed = [{ i: 0, label: 'Original audio', lang: 'ja' }]

    expect(findPinnedAudioTrack(refreshed, { label: 'Japanese', lang: 'ja' })).toBe(refreshed[0])
  })

  it('returns null when the selected rendition is no longer present', () => {
    expect(findPinnedAudioTrack(list, { label: 'Tamil', lang: 'ta' })).toBeNull()
  })

  it('returns null when no manual preference has been made', () => {
    expect(findPinnedAudioTrack(list, null)).toBeNull()
  })
})
