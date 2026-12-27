import { createContext, useContext, useEffect, useState, useCallback, useMemo, useRef, type ReactNode } from 'react'
import type { User, Session } from '@supabase/supabase-js'
import { supabase, DESKTOP_OAUTH_REDIRECT_URI } from '../lib/supabase'
import { setProfileStore, resetProfileStore } from '../lib/profile'
import { syncAscensionWithCloud, clearAscensionCache } from '../lib/ascension/ascensionStore'
import { toast } from '../lib/toast'
import { clearAccountLocalData, prepareAccountSwitch, syncNow } from '../lib/sync'
import { ElectronOAuthGuard, generateOAuthNonceHex } from '../lib/oauthState'

interface AuthContextValue {
  user: User | null
  session: Session | null
  loading: boolean
  username?: string
  signIn: (email: string, password: string) => Promise<{ error: Error | null }>
  signUp: (email: string, password: string, username?: string) => Promise<{ error: Error | null; needsConfirm?: boolean }>
  updateUsername: (username: string) => Promise<{ error: Error | null }>
  signInWithGoogle: () => Promise<{ error: Error | null }>
  signInWithOtp: (email: string) => Promise<{ error: Error | null }>
  signOut: () => Promise<void>
}

const AuthContext = createContext<AuthContextValue | null>(null)

export function AuthProvider({ children }: { children: ReactNode }) {
  const [user, setUser] = useState<User | null>(null)
  const [session, setSession] = useState<Session | null>(null)
  const [loading, setLoading] = useState(true)
  const [profileUsername, setProfileUsername] = useState<string | null>(null)
  const activeUserIdRef = useRef<string | null>(null)
  const oauthInFlightRef = useRef(false)
  const oauthTimeoutRef = useRef<ReturnType<typeof setTimeout> | null>(null)
  const consumedAuthCodesRef = useRef<Set<string>>(new Set())
  const electronOAuthGuardRef = useRef<ElectronOAuthGuard>(new ElectronOAuthGuard())

  const clearOAuthAttemptState = useCallback(() => {
    oauthInFlightRef.current = false
    electronOAuthGuardRef.current.clear()
    if (oauthTimeoutRef.current !== null) {
      clearTimeout(oauthTimeoutRef.current)
      oauthTimeoutRef.current = null
    }
  }, [])

  // Sync Supabase `profiles` into state and local store whenever user signs in
  const syncProfile = useCallback(async (u: User) => {
    try {
      const { data, error } = await supabase
        .from('profiles')
        .select('*')
        .eq('id', u.id)
        .maybeSingle()

      const userOAuthName = u.user_metadata?.full_name || u.user_metadata?.name || ''
      const userOAuthAvatar = u.user_metadata?.avatar_url || u.user_metadata?.picture || null
      const fallbackHandle =
        (u.user_metadata?.username as string) ||
        (u.email ? u.email.split('@')[0] : `user_${u.id.slice(0, 6)}`)
      const cleanHandle = fallbackHandle.toLowerCase().replace(/[^a-z0-9_-]/g, '')

      if (!error && data) {
        const assignedHandle = data.username || cleanHandle
        setProfileUsername(assignedHandle)
        setProfileStore({
          // ponytail: existing rows are the source of truth; Google name/avatar only seed first login
          name: data.display_name || assignedHandle,
          avatar: data.avatar_url || null,
          banner: data.banner_url || null,
          frame: data.frame || null,
          bio: data.bio || '',
          nameColor: data.name_color || null,
        })
        void syncAscensionWithCloud(u.id)
      } else if (!error) {
        // First login for this account (the lookup succeeded and found no row): initialize with this account's credentials
        setProfileUsername(cleanHandle)
        const initialProfile = {
          name: userOAuthName || cleanHandle,
          avatar: userOAuthAvatar,
          banner: null,
          frame: null,
          bio: '',
        }
        setProfileStore(initialProfile)

        await supabase.from('profiles').upsert(
          {
            id: u.id,
            username: cleanHandle,
            display_name: initialProfile.name,
            avatar_url: initialProfile.avatar,
            banner_url: null,
            frame: null,
            bio: '',
            updated_at: new Date().toISOString(),
          },
          { onConflict: 'id', ignoreDuplicates: true }
        )
      }
      // else: lookup failed (network/RLS). Do nothing: treating it as "first login" used to overwrite the saved name and picture with Google's.
    } catch (err) {
      console.warn('[AuthContext] syncProfile failed:', err)
    }
  }, [])

  useEffect(() => {
    // 1. Get initial session
    supabase.auth
      .getSession()
      .then(({ data: { session: s }, error }) => {
        if (error) {
          // If stored refresh token was revoked or invalid, purge only the broken auth session;
          // NEVER wipe local guest/offline library, profile, or ascension progress.
          if (error.message?.includes('Refresh Token') || (error as any).status === 400) {
            void supabase.auth.signOut({ scope: 'local' }).catch(() => {})
            toast('Your cloud session expired. Local data was kept; sign in again to sync.', 'error')
          }
        } else if (s) {
          const switched = prepareAccountSwitch(s.user.id)
          if (switched) {
            resetProfileStore()
            clearAscensionCache()
          }
          activeUserIdRef.current = s.user.id
          setSession(s)
          setUser(s.user)
          void syncProfile(s.user)
        }
        setLoading(false)
      })
      .catch(() => {
        setLoading(false)
      })

    // 2. Listen for auth state changes
    const {
      data: { subscription },
    } = supabase.auth.onAuthStateChange((event, s) => {
      setSession(s)
      setUser(s?.user ?? null)
      if (s?.user) {
        const switched = prepareAccountSwitch(s.user.id)
        if (switched) {
          resetProfileStore()
          clearAscensionCache()
        }
        activeUserIdRef.current = s.user.id
        // token refreshes / metadata updates must not re-pull the profile over local edits unless account switched
        if (event === 'SIGNED_IN' || event === 'INITIAL_SESSION' || switched) {
          void syncProfile(s.user)
        }
      } else {
        setProfileUsername(null)
        // Do NOT wipe local guest/offline profile or ascension on INITIAL_SESSION(null) or expired session.
        // Account-bound local data is cleared only on explicit signOut() or account switch.
      }
      setLoading(false)
    })

    // 3. Listen for desktop deep link auth callback (PKCE zenkai://auth/callback?code=... or legacy token)
    let unbindDeepLink: (() => void) | undefined
    const handleAuthCallback = async (payload: {
      token?: string
      code?: string
      state?: string | null
      error?: string
      errorDescription?: string | null
    }) => {
      if (!payload) return
      if (payload.error || payload.errorDescription) {
        clearOAuthAttemptState()
        void window.zenkai?.auth?.cancelOAuth?.().catch(() => {})
        toast(payload.errorDescription || payload.error || 'Google sign-in was cancelled.', 'error')
        setLoading(false)
        return
      }
      if (payload.code) {
        if (consumedAuthCodesRef.current.has(payload.code)) {
          return
        }
        // Validate OAuth CSRF state on Electron when a callback state or pending Electron attempt exists.
        if (typeof window !== 'undefined' && !window.zenkai?.auth?.beginOAuth) {
          const check = electronOAuthGuardRef.current.validateCallback(payload.state)
          if (!check.ok) {
            clearOAuthAttemptState()
            toast('Google sign-in verification failed. Please try again.', 'error')
            setLoading(false)
            return
          }
        }
        consumedAuthCodesRef.current.add(payload.code)
        try {
          const { data, error } = await supabase.auth.exchangeCodeForSession(payload.code)
          clearOAuthAttemptState()
          if (!error && data.session) {
            setSession(data.session)
            setUser(data.session.user)
            toast('Signed in successfully!')
          } else {
            toast(error?.message || 'Could not complete Google sign-in. Please try again.', 'error')
          }
        } catch (err: any) {
          clearOAuthAttemptState()
          toast(err?.message || 'Could not complete Google sign-in. Please try again.', 'error')
        }
        return
      }
      const token = payload.token
      if (!token) return
      // Native Rust desktop strictly requires PKCE authorization codes; reject legacy token-in-URI payloads.
      if (typeof window !== 'undefined' && window.zenkai?.auth?.beginOAuth) {
        console.warn('[auth] rejected legacy token-in-URI callback on Rust desktop (PKCE required)')
        return
      }
      try {
        const clean = token.replace(/^[?#]/, '')
        if (clean.includes('=')) {
          const params = new URLSearchParams(clean)
          const access = params.get('access_token')
          const refresh = params.get('refresh_token') || ''
          if (access) {
            const { data, error } = await supabase.auth.setSession({ access_token: access, refresh_token: refresh })
            clearOAuthAttemptState()
            if (!error && data.session) {
              setSession(data.session)
              setUser(data.session.user)
              toast('Signed in successfully via desktop link!')
              return
            }
          }
        }
        const { data, error } = await supabase.auth.setSession({ access_token: clean, refresh_token: '' })
        clearOAuthAttemptState()
        if (!error && data.session) {
          setSession(data.session)
          setUser(data.session.user)
          toast('Signed in successfully via desktop link!')
        } else {
          console.warn('[auth] deep link session establishment failed')
        }
      } catch {
        clearOAuthAttemptState()
        console.warn('[auth] deep link callback processing error')
      }
    }

    if (typeof window !== 'undefined' && window.zenkai?.onAuthCallback) {
      unbindDeepLink = window.zenkai.onAuthCallback((payload) => {
        void handleAuthCallback(payload)
      })
      if (window.zenkai.auth?.drainCallbacks) {
        void window.zenkai.auth
          .drainCallbacks()
          .then(({ callbacks }) => {
            for (const cb of callbacks ?? []) {
              void handleAuthCallback(cb)
            }
          })
          .catch(() => {})
      } else if (window.zenkai.app?.drainAuthCallbacks) {
        void window.zenkai.app
          .drainAuthCallbacks()
          .then(({ callbacks }) => {
            for (const cb of callbacks ?? []) {
              void handleAuthCallback(cb)
            }
          })
          .catch(() => {})
      }
    }

    return () => {
      subscription.unsubscribe()
      unbindDeepLink?.()
      clearOAuthAttemptState()
    }
  }, [syncProfile, clearOAuthAttemptState])

  const signIn = useCallback(
    async (email: string, password: string) => {
      try {
        const { data, error } = await supabase.auth.signInWithPassword({
          email: email.trim(),
          password,
        })
        if (error) throw error
        if (data.user) {
          const switched = prepareAccountSwitch(data.user.id)
          if (switched) {
            resetProfileStore()
            clearAscensionCache()
          }
          activeUserIdRef.current = data.user.id
        }
        setSession(data.session)
        setUser(data.user)
        if (data.user) void syncProfile(data.user)
        toast('Signed in successfully!')
        return { error: null }
      } catch (err: any) {
        const msg = err?.message || 'Failed to sign in'
        toast(msg)
        return { error: err }
      }
    },
    [syncProfile]
  )

  const signUp = useCallback(
    async (email: string, password: string, username?: string) => {
      try {
        const u = username?.trim().toLowerCase().replace(/[^a-z0-9_-]/g, '')
        const { data, error } = await supabase.auth.signUp({
          email: email.trim(),
          password,
          options: u ? { data: { username: u, username_chosen: true } } : undefined,
        })
        if (error) throw error

        if (data.user?.id && u) {
          try {
            localStorage.setItem(`zk:username_chosen:${data.user.id}`, 'true')
            await supabase.from('profiles').upsert(
              {
                id: data.user.id,
                username: u,
                display_name: u,
                updated_at: new Date().toISOString(),
              },
              { onConflict: 'id' }
            )
            await supabase.from('user_sync').upsert({
              user_id: data.user.id,
              username: u,
              updated_at: new Date().toISOString(),
            })
          } catch {
            // ignore
          }
        }

        const needsConfirm = !data.session && !!data.user
        if (needsConfirm) {
          toast('Account created! Please check your email to confirm.')
        } else {
          if (data.user) {
            const switched = prepareAccountSwitch(data.user.id)
            if (switched) {
              resetProfileStore()
              clearAscensionCache()
            }
            activeUserIdRef.current = data.user.id
          }
          setSession(data.session)
          setUser(data.user)
          if (data.user) void syncProfile(data.user)
          toast('Account created and signed in!')
        }
        return { error: null, needsConfirm }
      } catch (err: any) {
        const msg = err?.message || 'Failed to sign up'
        toast(msg)
        return { error: err }
      }
    },
    [syncProfile]
  )

  const updateUsername = useCallback(async (newUsername: string) => {
    try {
      const u = newUsername.trim().toLowerCase().replace(/[^a-z0-9_-]/g, '')
      if (u.length < 3) {
        throw new Error('Username must be at least 3 characters')
      }

      const { data, error } = await supabase.auth.updateUser({
        data: { username: u, username_chosen: true },
      })
      if (error) throw error
      if (data.user) {
        setUser(data.user)
        try {
          localStorage.setItem(`zk:username_chosen:${data.user.id}`, 'true')
        } catch {}
      }
      setProfileUsername(u)

      if (data.user?.id) {
        try {
          await supabase
            .from('profiles')
            .upsert({ id: data.user.id, username: u, updated_at: new Date().toISOString() }, { onConflict: 'id' })
          await supabase
            .from('user_sync')
            .upsert({ user_id: data.user.id, username: u, updated_at: new Date().toISOString() }, { onConflict: 'user_id' })
        } catch {
          // ignore
        }
      }
      toast(`Username updated to @${u}!`)
      return { error: null }
    } catch (err: any) {
      const msg = err?.message || 'Failed to update username'
      toast(msg, 'error')
      return { error: err }
    }
  }, [])

  const signInWithGoogle = useCallback(async () => {
    const isDesktop = typeof window !== 'undefined' && Boolean(window.zenkai?.isDesktop)
    if (oauthInFlightRef.current) {
      return { error: new Error('A Google sign-in attempt is already in progress. Finish it in your browser.') }
    }
    oauthInFlightRef.current = true
    try {
      if (isDesktop) {
        if (window.zenkai.auth?.beginOAuth) {
          await window.zenkai.auth.beginOAuth({
            redirectUri: DESKTOP_OAUTH_REDIRECT_URI,
            timeoutSecs: 300,
          })
        } else {
          // Track attempt lifetime/expiry and strictly validate echoed state without
          // mutating the exact registered redirectUri (Supabase owns PKCE verifier + provider state).
          electronOAuthGuardRef.current.begin(generateOAuthNonceHex(), Date.now(), 300_000, {
            requireStateMatch: false,
          })
        }
        const { data, error } = await supabase.auth.signInWithOAuth({
          provider: 'google',
          options: {
            redirectTo: DESKTOP_OAUTH_REDIRECT_URI,
            skipBrowserRedirect: true,
          },
        })
        if (error) throw error
        if (!data?.url) {
          throw new Error('Supabase did not return an OAuth authorization URL.')
        }
        if (window.zenkai.auth?.openAuthorizeUrl) {
          await window.zenkai.auth.openAuthorizeUrl(data.url)
        } else if (window.zenkai.system?.openExternal) {
          await window.zenkai.system.openExternal(data.url)
        } else {
          // Electron fallback: open in external browser via navigation lockdown or anchor
          window.open(data.url, '_blank', 'noopener,noreferrer')
        }
        oauthTimeoutRef.current = setTimeout(() => {
          clearOAuthAttemptState()
          void window.zenkai?.auth?.cancelOAuth?.().catch(() => {})
        }, 300_000)
        toast('Finish signing in with Google in your browser.')
        return { error: null }
      }

      const { error } = await supabase.auth.signInWithOAuth({
        provider: 'google',
        options: {
          redirectTo: `${window.location.origin}/auth/callback`,
        },
      })
      if (error) throw error
      return { error: null }
    } catch (err: any) {
      clearOAuthAttemptState()
      void window.zenkai?.auth?.cancelOAuth?.().catch(() => {})
      const msg = err?.message || 'Failed to initialize Google login'
      toast(msg, 'error')
      return { error: err instanceof Error ? err : new Error(msg) }
    }
  }, [clearOAuthAttemptState])

  const signInWithOtp = useCallback(async (email: string) => {
    try {
      const { error } = await supabase.auth.signInWithOtp({
        email: email.trim(),
      })
      if (error) throw error
      toast('Magic link sent to your email!')
      return { error: null }
    } catch (err: any) {
      const msg = err?.message || 'Failed to send magic link'
      toast(msg, 'error')
      return { error: err }
    }
  }, [])

  const signOut = useCallback(async () => {
    const uid = user?.id ?? activeUserIdRef.current
    try {
      clearOAuthAttemptState()
      consumedAuthCodesRef.current.clear()
      void window.zenkai?.auth?.cancelOAuth?.().catch(() => {})
      // Two-way sync (pull-then-push) before clearing local copy so an empty/stale device
      // never overwrites non-empty cloud data, and failed pulls abort the push safely.
      if (uid) {
        await Promise.race([syncNow(uid), new Promise((r) => setTimeout(r, 6000))]).catch(() => {})
      }
      clearAccountLocalData(uid ?? undefined)
      resetProfileStore()
      clearAscensionCache()
      await supabase.auth.signOut()
      activeUserIdRef.current = null
      setSession(null)
      setUser(null)
      setProfileUsername(null)
      toast('Signed out')
    } catch (err: any) {
      toast(err?.message || 'Error signing out', 'error')
    }
  }, [user?.id, clearOAuthAttemptState])

  const username =
    profileUsername ||
    (user?.user_metadata?.username as string | undefined) ||
    (user?.email ? user.email.split('@')[0] : undefined)

  const value = useMemo(
    () => ({
      user,
      session,
      loading,
      username,
      signIn,
      signUp,
      updateUsername,
      signInWithGoogle,
      signInWithOtp,
      signOut,
    }),
    [user, session, loading, username, signIn, signUp, updateUsername, signInWithGoogle, signInWithOtp, signOut]
  )

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>
}

export function useAuth() {
  const ctx = useContext(AuthContext)
  if (!ctx) {
    throw new Error('useAuth must be used within an AuthProvider')
  }
  return ctx
}
