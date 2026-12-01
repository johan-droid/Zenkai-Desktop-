import { sameTrack } from './partySync'

export type PartyAudioMode = 'sub' | 'dub'

export interface PartyAudioTrack {
  label: string
  lang: string
}

/** The AV fields announced by the party host on a heartbeat. */
export interface PartyAvSyncInput {
  /** When true, the guest's server, audio mode and exact rendition are locally authoritative. */
  ownAv: boolean
  hostEpisode?: number
  currentEpisode: number
  hostServer?: string
  currentServer: string
  hostAudio?: PartyAudioMode
  currentAudio: PartyAudioMode
  dubAvailable: boolean
  hostTrack?: PartyAudioTrack | null
  currentTrack?: PartyAudioTrack | null
}

export interface PartyAvSyncPlan {
  /** Episode remains host-controlled even when the guest chooses their own AV source. */
  wantEpisode: boolean
  wantServer: boolean
  wantAudio: boolean
  wantTrack: boolean
}

/**
 * Computes which parts of a host heartbeat a guest should adopt.
 *
 * A guest's "My own server & audio" preference only opts out of host AV
 * authority. Episode and playback-position synchronization remain shared.
 * Track selection is only meaningful after both sides are on the same server.
 */
export function getPartyAvSyncPlan(input: PartyAvSyncInput): PartyAvSyncPlan {
  const followHostAv = !input.ownAv
  const wantEpisode = Boolean(input.hostEpisode && input.hostEpisode !== input.currentEpisode)
  const wantServer =
    followHostAv && Boolean(input.hostServer) && input.hostServer !== input.currentServer
  const wantAudio =
    followHostAv &&
    Boolean(input.hostAudio) &&
    input.hostAudio !== input.currentAudio &&
    (input.hostAudio === 'sub' || input.dubAvailable)
  const wantTrack =
    followHostAv &&
    !wantServer &&
    Boolean(input.hostTrack) &&
    Boolean(input.currentTrack) &&
    !sameTrack(input.currentTrack, input.hostTrack)

  return { wantEpisode, wantServer, wantAudio, wantTrack }
}
