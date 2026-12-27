import { useCallback, useEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'

export const RUST_MIGRATION_NOTICE_KEY = 'zk:rust-rc-migration-notice:ack'

const FOCUSABLE_SELECTOR = [
  'button:not([disabled])',
  'a[href]',
  'input:not([disabled])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
].join(', ')

export interface FocusableLike {
  focus: () => void
  hasAttribute?: (name: string) => boolean
  getAttribute?: (name: string) => string | null
}

export interface InertSiblingLike {
  inert?: boolean
  getAttribute: (name: string) => string | null
  setAttribute: (name: string, value: string) => void
  removeAttribute: (name: string) => void
}

export function shouldShowRustMigrationNotice(
  runtime: { isRust?: boolean } | undefined,
  storage?: Pick<Storage, 'getItem'> | null,
): boolean {
  if (!runtime?.isRust) return false
  if (!storage) return true
  try {
    return storage.getItem(RUST_MIGRATION_NOTICE_KEY) !== '1'
  } catch {
    // Fail safe: if storage is unreadable, still inform the user before entry.
    return true
  }
}

export function isRustMigrationNoticeOpen(
  enabled: boolean,
  runtime: { isRust?: boolean } | undefined,
  acknowledged: boolean,
): boolean {
  return enabled && Boolean(runtime?.isRust) && !acknowledged
}

export function acknowledgeRustMigrationNotice(
  storage?: Pick<Storage, 'setItem'> | null,
): void {
  if (!storage) return
  try {
    storage.setItem(RUST_MIGRATION_NOTICE_KEY, '1')
  } catch {
    // Non-fatal: the dialog still closes for the current session.
  }
}

/**
 * Pure Tab / Shift+Tab focus-trap handler for the modal dialog.
 * Returns true if focus was redirected.
 */
export function handleModalTabKey(
  event: { key: string; shiftKey?: boolean; preventDefault: () => void },
  focusables: FocusableLike[],
  activeElement: unknown,
): boolean {
  if (event.key !== 'Tab' || focusables.length === 0) return false
  const first = focusables[0]
  const last = focusables[focusables.length - 1]
  const currentIdx = focusables.indexOf(activeElement as FocusableLike)

  if (focusables.length === 1) {
    event.preventDefault()
    first.focus()
    return true
  }
  if (event.shiftKey) {
    if (currentIdx <= 0) {
      event.preventDefault()
      last.focus()
      return true
    }
  } else if (currentIdx === -1 || currentIdx === focusables.length - 1) {
    event.preventDefault()
    first.focus()
    return true
  }
  return false
}

/**
 * Marks all sibling elements of `overlay` inside `container` as `inert` and
 * `aria-hidden="true"` so background content cannot receive clicks, keyboard
 * focus, or screen-reader navigation while the modal is open. Returns a cleanup
 * function that restores each sibling's exact prior state.
 */
export function applyBackgroundInert(
  siblings: ArrayLike<InertSiblingLike>,
  overlay: unknown,
): () => void {
  const snapshots: Array<{
    el: InertSiblingLike
    prevInert: boolean | undefined
    prevAriaHidden: string | null
  }> = []

  for (let i = 0; i < siblings.length; i++) {
    const el = siblings[i]
    if (el === overlay) continue
    snapshots.push({
      el,
      prevInert: el.inert,
      prevAriaHidden: el.getAttribute('aria-hidden'),
    })
    el.inert = true
    el.setAttribute('aria-hidden', 'true')
  }

  return () => {
    for (const snap of snapshots) {
      if (snap.prevInert === undefined) {
        snap.el.inert = false
      } else {
        snap.el.inert = snap.prevInert
      }
      if (snap.prevAriaHidden === null) {
        snap.el.removeAttribute('aria-hidden')
      } else {
        snap.el.setAttribute('aria-hidden', snap.prevAriaHidden)
      }
    }
  }
}

/**
 * Accessible startup notice shown exclusively inside the Rust-native RC runtime.
 * Electron and web builds never render this dialog.
 */
export function RustMigrationNotice({
  enabled = true,
  onOpenChange,
}: {
  enabled?: boolean
  onOpenChange?: (open: boolean) => void
}) {
  const [acknowledged, setAcknowledged] = useState(() => {
    if (typeof window === 'undefined') return false
    let ls: Storage | null = null
    try {
      ls = window.localStorage
    } catch {
      ls = null
    }
    return !shouldShowRustMigrationNotice(window.zenkai, ls)
  })

  const overlayRef = useRef<HTMLDivElement | null>(null)
  const dialogRef = useRef<HTMLDivElement | null>(null)
  const buttonRef = useRef<HTMLButtonElement | null>(null)
  const previousFocusRef = useRef<HTMLElement | null>(null)

  const runtime = typeof window !== 'undefined' ? window.zenkai : undefined
  const open = isRustMigrationNoticeOpen(enabled, runtime, acknowledged)

  useEffect(() => {
    onOpenChange?.(open)
  }, [open, onOpenChange])

  const dismiss = useCallback(() => {
    try {
      acknowledgeRustMigrationNotice(typeof window !== 'undefined' ? window.localStorage : null)
    } catch {
      // Ignore storage errors so users are never trapped in the dialog.
    }
    setAcknowledged(true)
  }, [])

  useEffect(() => {
    if (!open || typeof document === 'undefined') return

    // Save prior focus and move focus into the modal primary button.
    previousFocusRef.current =
      document.activeElement instanceof HTMLElement ? document.activeElement : null
    buttonRef.current?.focus()

    // Prevent background clicks, focus, and screen-reader access.
    const overlay = overlayRef.current
    const restoreInert =
      overlay && overlay.parentElement
        ? applyBackgroundInert(overlay.parentElement.children as ArrayLike<InertSiblingLike>, overlay)
        : () => {}

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault()
        dismiss()
        return
      }
      if (e.key === 'Tab' && dialogRef.current) {
        const nodes = Array.from(
          dialogRef.current.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR),
        )
        handleModalTabKey(e, nodes, document.activeElement)
      }
    }

    window.addEventListener('keydown', onKeyDown)
    return () => {
      window.removeEventListener('keydown', onKeyDown)
      restoreInert()
      const prev = previousFocusRef.current
      previousFocusRef.current = null
      if (prev && prev.isConnected && typeof prev.focus === 'function') {
        prev.focus()
      }
    }
  }, [open, dismiss])

  if (!open || typeof document === 'undefined') return null

  return createPortal(
    <div
      ref={overlayRef}
      className="fixed inset-0 z-[120] flex items-center justify-center bg-black/80 p-4 backdrop-blur-sm"
      role="presentation"
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="rust-rc-migration-title"
        aria-describedby="rust-rc-migration-desc"
        className="w-full max-w-lg rounded-2xl border border-zinc-700 bg-zinc-950 p-6 text-zinc-100 shadow-2xl"
      >
        <p className="text-xs font-semibold uppercase tracking-wider text-amber-400">
          Zenkai 2 · Rust Release Candidate
        </p>
        <h2 id="rust-rc-migration-title" className="mt-1 text-xl font-bold text-white">
          Separate Profile Notice
        </h2>
        <div id="rust-rc-migration-desc" className="mt-3 space-y-2 text-sm leading-relaxed text-zinc-300">
          <p>
            Automatic Electron-to-Rust profile migration is{' '}
            <strong className="text-white">unavailable in this Release Candidate</strong>.
          </p>
          <ul className="list-disc space-y-1.5 pl-5 text-zinc-300">
            <li>
              Your existing Electron profile and saved data remain completely{' '}
              <strong className="text-white">untouched</strong>.
            </li>
            <li>
              This Rust RC uses a <strong className="text-white">separate profile</strong>{' '}
              and starts without importing Electron history, preferences, or offline chapters.
            </li>
            <li>
              You can continue using your existing Electron installation side by side at any time.
            </li>
          </ul>
        </div>
        <div className="mt-6 flex justify-end">
          <button
            ref={buttonRef}
            type="button"
            autoFocus
            onClick={dismiss}
            className="rounded-xl bg-rose-600 px-5 py-2.5 text-sm font-semibold text-white transition hover:bg-rose-500 focus:outline-none focus-visible:ring-2 focus-visible:ring-rose-400 focus-visible:ring-offset-2 focus-visible:ring-offset-zinc-950"
          >
            I understand — continue to Rust RC
          </button>
        </div>
      </div>
    </div>,
    document.body,
  )
}
