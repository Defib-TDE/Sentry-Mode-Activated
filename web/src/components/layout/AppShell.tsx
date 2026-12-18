import { useState, useEffect, useRef } from "react"
import { Outlet, useLocation } from "react-router-dom"
import { ThemeToggle } from "./ThemeToggle"
import { Sidebar } from "./Sidebar"
import { MobileNav } from "./MobileNav"
import { ConnectionBanner } from "./ConnectionBanner"
import { HolidayLights, HolidayTheme } from "./Holiday"
import { cn } from "@/lib/utils"
import { KeepAwakeProvider } from "@/hooks/useKeepAwake"
import { AwayModeProvider } from "@/hooks/useAwayMode"
import { ConnectionProvider } from "@/hooks/useConnectionStatus"

// Prefetch common next routes on idle; exclude heavy and uncommon screens.
const PREFETCH_ROUTES: Array<() => Promise<unknown>> = [
  () => import("@/pages/Drives"),
  () => import("@/pages/Files"),
  () => import("@/pages/Settings"),
  () => import("@/pages/Logs"),
]

export function AppShell() {
  // Persist the sidebar collapse choice.
  const [sidebarCollapsed, setSidebarCollapsed] = useState(() => {
    try {
      return localStorage.getItem("sidebar-collapsed") === "1"
    } catch {
      return false
    }
  })
  // Respect Save-Data and slow connections when warming route modules.
  useEffect(() => {
    const conn = (navigator as Navigator & {
      connection?: { saveData?: boolean; effectiveType?: string }
    }).connection
    if (conn?.saveData) return
    if (conn?.effectiveType === "slow-2g" || conn?.effectiveType === "2g") return

    const idle = (window as Window & {
      requestIdleCallback?: (cb: () => void, opts?: { timeout: number }) => number
    }).requestIdleCallback ?? ((cb: () => void) => setTimeout(cb, 1500))

    const handle = idle(() => {
      PREFETCH_ROUTES.forEach((load) => { load().catch(() => {}) })
    }, { timeout: 3000 })

    return () => {
      const cancel = (window as Window & {
        cancelIdleCallback?: (handle: number) => void
      }).cancelIdleCallback
      if (cancel && typeof handle === "number") cancel(handle)
    }
  }, [])

  const { pathname } = useLocation()
  const fullBleed = pathname.startsWith("/viewer")
  const mainRef = useRef<HTMLElement>(null)
  useEffect(() => {
    const main = mainRef.current
    if (!main) return
    const onScroll = () => { main.dataset.scrolled = main.scrollTop > 16 ? "1" : "" }
    onScroll()
    main.addEventListener("scroll", onScroll, { passive: true })
    return () => main.removeEventListener("scroll", onScroll)
  }, [])

  return (
    <ConnectionProvider>
      <AwayModeProvider>
        <KeepAwakeProvider>
        <div className="app-frame flex h-full" data-sidebar={sidebarCollapsed ? "collapsed" : "expanded"}>
          <div className="hidden md:block">
            <Sidebar
              collapsed={sidebarCollapsed}
              onToggle={() =>
                setSidebarCollapsed((c) => {
                  const next = !c
                  try {
                    localStorage.setItem("sidebar-collapsed", next ? "1" : "0")
                  } catch {
                    /* ignore */
                  }
                  return next
                })
              }
            />
          </div>

          <MobileNav />

          <HolidayTheme />

          <main
            ref={mainRef}
            data-holiday-cards={fullBleed ? undefined : ""}
            className={cn(
              "flex-1 overflow-y-auto",
              fullBleed && "flex flex-col"
            )}
          >
            <div className="sticky top-0 z-[500] flex min-h-11 items-center justify-between gap-3 border-b border-white/10 bg-slate-950/75 px-4 py-1 backdrop-blur-xl md:hidden" style={{ paddingTop: "max(0.25rem, env(safe-area-inset-top))" }}>
              <HolidayLights />
              <span className="text-sm font-semibold tracking-tight text-slate-50">Sentry USB</span>
              <ThemeToggle compact />
            </div>
            {!fullBleed && (
              <div className="sticky top-0 z-[500] hidden justify-end px-6 pt-3 md:flex">
                <ThemeToggle />
              </div>
            )}

            {!fullBleed && (
              <div className="relative hidden h-0 md:block">
                <HolidayLights />
              </div>
            )}

            {/* Bound card width on wide or zoomed-out viewports. The Viewer is
                a video player, not a page of cards: it takes the whole window,
                less whatever the connection banner needs while it is up. */}
            <div key={pathname} className={cn("page-enter w-full @container", fullBleed ? "mx-auto flex min-h-0 flex-1 flex-col p-2 pb-[calc(4.5rem+env(safe-area-inset-bottom))] md:p-3 md:pb-3" : "max-w-[min(100%,1600px)] p-4 pb-[calc(5.5rem+env(safe-area-inset-bottom))] md:p-6 md:pb-8")}>
              <ConnectionBanner />
              <Outlet />
            </div>
          </main>
        </div>
        </KeepAwakeProvider>
      </AwayModeProvider>
    </ConnectionProvider>
  )
}
