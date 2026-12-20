import { useState, type ReactNode } from "react"
import { NavLink, useLocation } from "react-router-dom"
import {
  BoltIcon,
  CardiologyIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  DashboardIcon,
  FolderOpenIcon,
  LocationOnIcon,
  LogoutIcon,
  MenuIcon,
  ReceiptLongIcon,
  SettingsIcon,
  ShieldIcon,
  TimerIcon,
  VideocamIcon,
  WifiIcon,
} from "@/components/icons"
import { cn } from "@/lib/utils"
import { VersionLabel } from "./DeveloperBuild"
import { BrandHolidayHat, HolidayLights, HolidayOrnaments, SidebarDrift } from "./Holiday"
import { useAwayMode } from "@/hooks/useAwayMode"
import { useKeepAwake } from "@/hooks/useKeepAwake"
import { useUpdateAvailable } from "@/hooks/useUpdateAvailable"
import { useConnectionStatus } from "@/hooks/useConnectionStatus"
import { useAuth } from "@/hooks/useAuth"
import { useEnergyEnabled } from "@/hooks/useEnergyEnabled"
import { libraryActive, moreActive, pathUnder, tripsActive } from "@/lib/shellPaths"
import { ThemeToggle } from "./ThemeToggle"

interface SidebarProps {
  collapsed: boolean
  onToggle: () => void
}

/** A label that appears beside an icon while the sidebar is collapsed. */
function SideTip({ label, show, children }: { label: string; show: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(false)
  if (!show) return children
  return (
    <div
      className="relative"
      onMouseEnter={() => setOpen(true)}
      onMouseLeave={() => setOpen(false)}
      onFocus={() => setOpen(true)}
      onBlur={() => setOpen(false)}
    >
      {children}
      <span
        role="tooltip"
        className={cn(
          "pointer-events-none absolute left-full top-1/2 z-50 ml-3 -translate-y-1/2 whitespace-nowrap rounded-lg bg-slate-900 px-2.5 py-1.5 text-xs font-medium text-slate-50 shadow-lg ring-1 ring-white/15 transition-opacity duration-150",
          open ? "opacity-100" : "opacity-0",
        )}
      >
        {label}
      </span>
    </div>
  )
}

export function Sidebar({ collapsed, onToggle }: SidebarProps) {
  const { status: awayModeStatus } = useAwayMode()
  const { status } = useKeepAwake()
  const isAwake = status.state === "active" || status.state === "pending"
  const { available: updateAvailable } = useUpdateAvailable()
  const { state: connState } = useConnectionStatus()
  const { authRequired, logout } = useAuth()
  const energy = useEnergyEnabled()
  const { pathname } = useLocation()
  const navItems = [
    { to: "/", icon: DashboardIcon, label: "Dashboard", end: true, on: pathname === "/" },
    { to: "/viewer", icon: VideocamIcon, label: "Viewer", on: pathUnder(pathname, "/viewer") },
    { to: "/trips", icon: LocationOnIcon, label: "Trips", on: tripsActive(pathname) },
    ...(energy ? [{ to: "/energy", icon: BoltIcon, label: "Energy", on: pathUnder(pathname, "/energy") }] : []),
    { to: "/files", icon: FolderOpenIcon, label: "Library", on: libraryActive(pathname) },
    { to: "/logs", icon: ReceiptLongIcon, label: "Logs", on: pathUnder(pathname, "/logs") },
    { to: "/settings", icon: SettingsIcon, label: "Settings", on: pathUnder(pathname, "/settings") },
    { to: "/more", icon: MenuIcon, label: "More", on: moreActive(pathname) },
  ]

  return (
    <aside
      className="glass-sidebar fixed left-0 top-0 z-30 flex h-full flex-col overflow-visible"
    >
      <HolidayLights />
      {!collapsed && <HolidayOrnaments />}
      <div className={cn("flex min-h-16 items-center gap-3 px-4 py-3", collapsed && "justify-center px-2")}>
        <SideTip label="Sentry USB" show={collapsed}>
          <div className="holiday-brand-tile relative flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-blue-500/20">
            <ShieldIcon className="h-5 w-5 text-blue-400" />
            <BrandHolidayHat />
          </div>
        </SideTip>
        {!collapsed && (
          <div>
            <span className="whitespace-nowrap text-lg font-semibold tracking-tight text-slate-100" style={{ fontFamily: '"Inter", -apple-system, system-ui, sans-serif' }}>
              Sentry USB
            </span>
            <VersionLabel />
          </div>
        )}
      </div>

      <nav className="flex-1 space-y-1 px-2 py-4">
        {navItems.map((item) => {
          const showBadge = updateAvailable && item.to === "/settings"
          return (
            <SideTip key={item.to} label={showBadge ? `${item.label}, update` : item.label} show={collapsed}>
            <NavLink
              to={item.to}
              end={item.end}
              aria-label={collapsed ? item.label : undefined}
              aria-current={item.on ? "page" : undefined}
              className={cn(
                "flex min-h-11 items-center gap-3 rounded-xl px-3 text-sm font-medium transition active:scale-[0.98]",
                collapsed && "justify-center px-0",
                item.on
                  ? "bg-white/10 text-slate-50"
                  : "text-slate-400 hover:bg-white/5 hover:text-slate-200"
              )}
            >
              <span className="relative shrink-0">
                <item.icon className="h-5 w-5" />
                {showBadge && (
                  <span className="absolute -right-1 -top-1 h-2 w-2 rounded-full bg-amber-400" />
                )}
              </span>
              {!collapsed && (
                <span className="flex flex-1 items-center justify-between whitespace-nowrap">
                  {item.label}
                  {showBadge && (
                    <span className="rounded-full bg-amber-500/20 px-1.5 py-0.5 text-[10px] font-medium text-amber-400">
                      Update
                    </span>
                  )}
                </span>
              )}
            </NavLink>
            </SideTip>
          )
        })}
      </nav>

      <SideTip label="Appearance" show={collapsed}>
        <ThemeToggle hideLabel={collapsed} compact={collapsed} menu="up" className={cn("mx-2 mb-1", collapsed && "px-0")} />
      </SideTip>

      <SideTip label={connState === "connected" ? "Connected" : connState === "reconnecting" ? "Reconnecting" : "Offline"} show={collapsed}>
      <div
        className={cn(
        "mx-2 mb-1 flex items-center gap-2 rounded-lg px-3 py-2 text-xs",
        collapsed && "justify-center px-0",
        connState === "connected" ? "text-emerald-400" : connState === "reconnecting" ? "text-amber-400" : "text-red-400"
      )}>
        <span className={cn(
          "h-2 w-2 shrink-0 rounded-full",
          connState === "connected" ? "bg-emerald-400" : connState === "reconnecting" ? "bg-amber-400 animate-pulse" : "bg-red-400"
        )} />
        {!collapsed && (
          <span className="opacity-70">
            {connState === "connected" ? "Connected" : connState === "reconnecting" ? "Reconnecting" : "Offline"}
          </span>
        )}
      </div>
      </SideTip>

      {awayModeStatus.state === "active" && (
        <SideTip label="Away Mode" show={collapsed}>
        <div className={cn("mx-2 mb-1 flex items-center gap-2 rounded-lg px-3 py-2 text-xs text-blue-400", collapsed && "justify-center px-0")}>
          <WifiIcon className="h-3.5 w-3.5 animate-pulse" />
          {!collapsed && (
            <span className="opacity-70">Away Mode</span>
          )}
        </div>
        </SideTip>
      )}

      {isAwake && (
        <SideTip label={status.state === "active" ? "Keeping awake" : "Waiting for archive"} show={collapsed}>
        <div
          className={cn(
          "mx-2 mb-2 flex items-center gap-2 rounded-lg px-3 py-2 text-xs",
          collapsed && "justify-center px-0",
          status.state === "active"
            ? "text-rose-400"
            : "text-amber-400"
        )}>
          {status.state === "active" ? (
            <CardiologyIcon className="h-3.5 w-3.5 animate-pulse" />
          ) : (
            <TimerIcon className="h-3.5 w-3.5 animate-pulse" />
          )}
          {!collapsed && (
            <span className="opacity-70">
              {status.state === "active" ? "Keeping awake" : "Waiting for archive..."}
            </span>
          )}
        </div>
        </SideTip>
      )}

      {authRequired && (
        <SideTip label="Logout" show={collapsed}>
        <button
          onClick={logout}
          aria-label={collapsed ? "Logout" : undefined}
          className={cn(
            "mx-2 mb-1 flex min-h-11 w-[calc(100%-1rem)] items-center gap-2 rounded-lg px-3 py-2 text-xs text-slate-600 transition-colors hover:bg-white/5 hover:text-slate-400",
            collapsed && "justify-center px-0"
          )}
        >
          <LogoutIcon className="h-3.5 w-3.5 shrink-0" />
          {!collapsed && <span>Logout</span>}
        </button>
        </SideTip>
      )}

      <SideTip label="Expand sidebar" show={collapsed}>
        <button
          type="button"
          onClick={onToggle}
          aria-pressed={collapsed}
          aria-label={collapsed ? "Expand sidebar" : "Collapse sidebar"}
          className={cn(
            "mx-2 mb-3 mt-1 flex min-h-11 items-center gap-3 rounded-xl px-3 text-sm font-medium text-slate-300 transition hover:bg-white/10 hover:text-slate-50 active:scale-[0.98]",
            collapsed && "justify-center px-0",
          )}
        >
          {collapsed ? <ChevronRightIcon className="h-5 w-5" /> : <ChevronLeftIcon className="h-5 w-5 shrink-0" />}
          {!collapsed && <span>Collapse</span>}
        </button>
      </SideTip>
      <SidebarDrift />
    </aside>
  )
}
