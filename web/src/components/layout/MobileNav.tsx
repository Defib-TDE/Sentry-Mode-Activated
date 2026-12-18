import { useEffect, useState } from "react"
import { NavLink, useLocation } from "react-router-dom"
import { BoltIcon, DashboardIcon, FolderOpenIcon, LocationOnIcon, MenuIcon, VideocamIcon } from "@/components/icons"
import { cn } from "@/lib/utils"
import { useEnergyEnabled } from "@/hooks/useEnergyEnabled"
import { libraryActive, moreActive, pathUnder, tripsActive } from "@/lib/shellPaths"
import More from "@/pages/More"

/** Phone navigation: five tabs along the bottom. More opens the rest. */
export function MobileNav() {
  const energy = useEnergyEnabled()
  const { pathname } = useLocation()
  const [moreOpen, setMoreOpen] = useState(false)
  useEffect(() => { setMoreOpen(false) }, [pathname])
  const tabs = [
    { to: "/", label: "Dashboard", icon: DashboardIcon, on: pathname === "/" },
    { to: "/viewer", label: "Viewer", icon: VideocamIcon, on: pathUnder(pathname, "/viewer") },
    energy
      ? { to: "/energy", label: "Energy", icon: BoltIcon, on: pathUnder(pathname, "/energy") }
      : { to: "/files", label: "Library", icon: FolderOpenIcon, on: libraryActive(pathname) },
    { to: "/drives", label: "Trips", icon: LocationOnIcon, on: tripsActive(pathname) },
  ]
  const moreOn = moreActive(pathname) || moreOpen
  return (
    <>
      {moreOpen && (
        <div className="fixed inset-0 z-[650] md:hidden">
          <button type="button" aria-label="Close more" className="absolute inset-0 bg-black/50" onClick={() => setMoreOpen(false)} />
          <div className="absolute inset-x-0 bottom-[calc(4.25rem+env(safe-area-inset-bottom))] max-h-[70dvh] overflow-y-auto rounded-t-3xl border border-white/10 bg-slate-950/95 p-4 shadow-2xl backdrop-blur-xl">
            <More />
          </div>
        </div>
      )}
      <nav
        aria-label="Primary"
        className="fixed inset-x-0 bottom-0 z-[700] border-t border-white/10 bg-slate-950/90 px-1 backdrop-blur-xl md:hidden"
        style={{ paddingBottom: "env(safe-area-inset-bottom)" }}
      >
        <ul className="grid grid-cols-5">
          {tabs.map((tab) => (
            <li key={tab.to}>
              <NavLink
                to={tab.to}
                end={tab.to === "/"}
                onClick={() => setMoreOpen(false)}
                className={cn(
                  "flex min-h-11 flex-col items-center justify-center gap-0.5 text-[11px] font-medium transition active:scale-95",
                  tab.on ? "text-slate-50" : "text-slate-500",
                )}
              >
                <tab.icon className="h-5 w-5" />
                {tab.label}
              </NavLink>
            </li>
          ))}
          <li>
            <button
              type="button"
              aria-expanded={moreOpen}
              aria-label="More"
              onClick={() => setMoreOpen((open) => !open)}
              className={cn(
                "flex min-h-11 w-full flex-col items-center justify-center gap-0.5 text-[11px] font-medium transition active:scale-95",
                moreOn ? "text-slate-50" : "text-slate-500",
              )}
            >
              <MenuIcon className="h-5 w-5" />
              More
            </button>
          </li>
        </ul>
      </nav>
    </>
  )
}
