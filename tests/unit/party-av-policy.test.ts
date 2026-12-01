import { describe, expect, it } from 'vitest'
import { getPartyAvSyncPlan } from '../../src/renderer/src/lib/partyAvPolicy'

const track = (label: string, lang: string) => ({ label, lang })

const base = {
  ownAv: false,
  hostEpisode: 8,
  currentEpisode: 7,
  hostServer: 'megaplay',
  currentServer: 'flixcloud',
  hostAudio: 'dub' as const,
  currentAudio: 'sub' as const,
  dubAvailable: true,
  hostTrack: track('English', 'en'),
  currentTrack: track('Japanese', 'ja'),
}

describe('watch-party guest AV authority', () => {
  it('follows the host AV state by default while also following episode changes', () => {
    expect(getPartyAvSyncPlan(base)).toEqual({
      wantEpisode: true,
      wantServer: true,
      wantAudio: true,
      // Do not apply an audio rendition from a server that is about to change.
      wantTrack: false,
    })
  })

  it('lets a guest keep their own server and audio without disabling episode sync', () => {
    expect(getPartyAvSyncPlan({ ...base, ownAv: true })).toEqual({
      wantEpisode: true,
      wantServer: false,
      wantAudio: false,
      wantTrack: false,
    })
  })

  it('does not ask the guest to switch audio when the host dub is unavailable locally', () => {
    expect(getPartyAvSyncPlan({
      ...base,
      hostServer: 'megaplay',
      currentServer: 'megaplay',
      dubAvailable: false,
    })).toMatchObject({
      wantEpisode: true,
      wantServer: false,
      wantAudio: false,
    })
  })

  it('still follows a host subtitle-mode change when no dub is available', () => {
    expect(getPartyAvSyncPlan({
      ...base,
      hostServer: 'megaplay',
      currentServer: 'megaplay',
      hostAudio: 'sub',
      currentAudio: 'dub',
      dubAvailable: false,
    }).wantAudio).toBe(true)
  })

  it('follows an exact host rendition only when the local stream is already on the same server', () => {
    const matchingServer = getPartyAvSyncPlan({
      ...base,
      hostServer: 'megaplay',
      currentServer: 'megaplay',
    })
    expect(matchingServer.wantTrack).toBe(true)

    const switchingServer = getPartyAvSyncPlan(base)
    expect(switchingServer.wantTrack).toBe(false)
  })

  it('does not re-apply an unchanged host state', () => {
    expect(getPartyAvSyncPlan({
      ...base,
      hostEpisode: 7,
      currentEpisode: 7,
      hostServer: 'megaplay',
      currentServer: 'megaplay',
      hostAudio: 'sub',
      currentAudio: 'sub',
      hostTrack: track('Japanese', 'ja'),
      currentTrack: track('Japanese', 'ja'),
    })).toEqual({
      wantEpisode: false,
      wantServer: false,
      wantAudio: false,
      wantTrack: false,
    })
  })
})
