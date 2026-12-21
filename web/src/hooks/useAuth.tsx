import { createContext, useContext, useState, useEffect, useRef, type ReactNode } from "react"
import { videoIsLoading } from "@/lib/videoPriority"

type AuthState = "loading" | "authenticated" | "unauthenticated" | "unreachable"
interface AuthContextValue {
  state: AuthState
  authRequired: boolean
  login: (username: string, password: string, remember?: boolean) => Promise<string | null>
  logout: () => Promise<void>
  retry: () => void
}
const AuthContext = createContext<AuthContextValue>({
  state: "loading", authRequired: false,
  login: async () => null, logout: async () => {}, retry: () => {},
})
export function useAuth() { return useContext(AuthContext) }

export function AuthProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<AuthState>("loading")
  const [authRequired, setAuthRequired] = useState(false)
  const generation = useRef(0)
  const activeCheck = useRef<AbortController | null>(null)
  const mutating = useRef(false)
  const mounted = useRef(false)
  const checkAuthRef = useRef<() => void>(() => {})
  const recheckTimer = useRef<number | null>(null)

  useEffect(() => {
    mounted.current = true
    let stopped = false
    const checkAuth = () => {
      if (stopped || mutating.current || activeCheck.current) return
      if (videoIsLoading()) return
      const request = new AbortController()
      activeCheck.current = request
      const ticket = generation.current
      const current = () => !stopped && !request.signal.aborted && generation.current === ticket
      return fetch("/api/auth/check", { signal: request.signal })
        .then((response) => {
          if (!response.ok) throw new Error("Authentication check failed")
          return response.json()
        })
        .then((data) => {
          if (!current()) return
          setAuthRequired(data.auth_required)
          setState(data.authenticated || !data.auth_required ? "authenticated" : "unauthenticated")
        })
        .catch(() => {
          // A failed check is not a session. The first failure asks the user
          // to retry; a later poll leaves the current screen as it is and
          // tries again in a few seconds.
          if (!current()) return
          setState((previous) => previous === "loading" ? "unreachable" : previous)
          if (recheckTimer.current != null) window.clearTimeout(recheckTimer.current)
          recheckTimer.current = window.setTimeout(() => { if (!stopped) checkAuthRef.current() }, 3000)
        })
        .finally(() => { if (activeCheck.current === request) activeCheck.current = null })
    }
    checkAuthRef.current = () => { void checkAuth() }
    const onUnauthorized = () => { if (!stopped) setState("unauthenticated") }
    window.addEventListener("sentryusb-unauthorized", onUnauthorized)
    void checkAuth()
    const interval = setInterval(checkAuth, 10_000)
    return () => {
      stopped = true
      mounted.current = false
      activeCheck.current?.abort()
      activeCheck.current = null
      window.removeEventListener("sentryusb-unauthorized", onUnauthorized)
      if (recheckTimer.current != null) window.clearTimeout(recheckTimer.current)
      clearInterval(interval)
    }
  }, [])

  const beginMutation = () => {
    generation.current++
    mutating.current = true
    activeCheck.current?.abort()
    activeCheck.current = null
    return generation.current
  }
  async function login(username: string, password: string, remember = false): Promise<string | null> {
    const ticket = beginMutation()
    try {
      const response = await fetch("/api/auth/login", {
        method: "POST", headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ username, password, remember }),
      })
      if (response.ok) {
        const check = await fetch("/api/auth/check")
        const data = check.ok ? await check.json() : null
        if (data?.authenticated === true) {
          if (mounted.current && generation.current === ticket) setState("authenticated")
          return null
        }
        return "Sign-in didn't stick on this browser. Try again, or clear this site's cookies."
      }
      const data = await response.json()
      return data.error || "Invalid username or password"
    } catch { return "Connection failed. Please try again." }
    finally { if (generation.current === ticket) mutating.current = false }
  }
  async function logout() {
    const ticket = beginMutation()
    try {
      await fetch("/api/auth/logout", { method: "POST" }).catch(() => {})
      if (mounted.current && generation.current === ticket) setState("unauthenticated")
    } finally { if (generation.current === ticket) mutating.current = false }
  }

  const retry = () => {
    setState("loading")
    checkAuthRef.current()
  }

  return <AuthContext.Provider value={{ state, authRequired, login, logout, retry }}>{children}</AuthContext.Provider>
}
