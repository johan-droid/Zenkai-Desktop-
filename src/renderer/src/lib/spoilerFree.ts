import { useCallback, useEffect, useState } from 'react'

/**
 * In Electron, `window.zenkai.settings` (`settings.json`) is the authoritative
 * source of truth. `localStorage` (`zk:spoilerFree`) is strictly a synchronous
 * initial-paint cache (authoritative only in plain browser mode without IPC).
 */
const STORAGE_KEY = 'zk:spoilerFree'
const CHANGE_EVENT = 'zk:spoiler-free-change'

let mutationSeq = 0

function readLocal(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) === '1'
  } catch {
    return false
  }
}

function writeLocal(value: boolean): void {
  try {
    localStorage.setItem(STORAGE_KEY, value ? '1' : '0')
  } catch {
    // ignore storage errors
  }
}

export function isEpisodeSpoilerMasked(
  epNum: number,
  opts: { spoilerFree: boolean; currentEp?: number; watchedUpTo?: number },
): boolean {
  if (!opts.spoilerFree) return false
  if (opts.currentEp !== undefined && epNum === opts.currentEp) return false
  const watched = opts.watchedUpTo ?? 0
  return epNum > watched
}

export function useSpoilerFree(): [boolean, (next: boolean) => void] {
  const [enabled, setEnabled] = useState<boolean>(() => readLocal())

  useEffect(() => {
    let active = true
    const seqAtMount = mutationSeq
    const api = (window as unknown as {
      zenkai?: {
        settings?: {
          get: () => Promise<{ spoilerFree?: boolean }>
        }
      }
    }).zenkai

    if (api?.settings?.get) {
      void api.settings
        .get()
        .then((s) => {
          // Never overwrite a newer local user mutation that happened while get() was in flight
          if (!active || mutationSeq !== seqAtMount) return
          if (typeof s?.spoilerFree === 'boolean') {
            writeLocal(s.spoilerFree)
            setEnabled(s.spoilerFree)
            window.dispatchEvent(new CustomEvent(CHANGE_EVENT, { detail: s.spoilerFree }))
          }
        })
        .catch(() => {})
    }

    const onSync = (ev: Event) => {
      const detail = (ev as CustomEvent<boolean>).detail
      if (typeof detail === 'boolean') setEnabled(detail)
    }
    window.addEventListener(CHANGE_EVENT, onSync)
    return () => {
      active = false
      window.removeEventListener(CHANGE_EVENT, onSync)
    }
  }, [])

  const update = useCallback((next: boolean) => {
    const prev = readLocal()
    const mySeq = ++mutationSeq
    writeLocal(next)
    setEnabled(next)
    window.dispatchEvent(new CustomEvent(CHANGE_EVENT, { detail: next }))

    const api = (window as unknown as {
      zenkai?: {
        settings?: {
          set: (patch: { spoilerFree: boolean }) => Promise<{ spoilerFree?: boolean }>
        }
      }
    }).zenkai
    if (api?.settings?.set) {
      void api.settings
        .set({ spoilerFree: next })
        .then((saved) => {
          if (mutationSeq !== mySeq) return
          if (typeof saved?.spoilerFree === 'boolean' && saved.spoilerFree !== next) {
            writeLocal(saved.spoilerFree)
            setEnabled(saved.spoilerFree)
            window.dispatchEvent(new CustomEvent(CHANGE_EVENT, { detail: saved.spoilerFree }))
          }
        })
        .catch(() => {
          // IPC persistence failed: revert UI & cache to previous authoritative value
          if (mutationSeq !== mySeq) return
          writeLocal(prev)
          setEnabled(prev)
          window.dispatchEvent(new CustomEvent(CHANGE_EVENT, { detail: prev }))
        })
    }
  }, [])

  return [enabled, update]
}
