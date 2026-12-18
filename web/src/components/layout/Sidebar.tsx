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
    { to: "/drives", icon: LocationOnIcon, label: "Trips", on: tripsActive(pathname) },
    ...(energy ? [{ to: "/energy", icon: BoltIcon, label: "Energy", on: pathUnder(pathname, "/energy") }] : []),
    { to: "/files", icon: FolderOpenIcon, label: "Library", on: libraryActive(pathname) },
    { to: "/logs", icon: ReceiptLongIcon, label: "Logs", on: pathUnder(pathname, "/logs") },
    { to: "/settings", icon: SettingsIcon, label: "Settings", on: pathUnder(pathname, "/settings") },
    { to: "/more", icon: MenuIcon, label: "More", on: moreActive(pathname) },
  ]

  return (
    <aside
      className={cn(
        "glass-sidebar fixed left-0 top-0 z-30 flex h-full flex-col transition-all duration-300",
        collapsed ? "w-16" : "w-56"
      )}
    >
      <HolidayLights />
      {!collapsed && <HolidayOrnaments />}
      <div className="flex min-h-16 items-center gap-3 px-4 py-3">
        <div className="holiday-brand-tile relative flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-blue-500/20">
          <ShieldIcon className="h-5 w-5 text-blue-400" />
          <BrandHolidayHat />
        </div>
        {!collapsed && (
          <div>
            <span className="text-lg font-semibold tracking-tight text-slate-100" style={{ fontFamily: '"Inter", -apple-system, system-ui, sans-serif' }}>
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
            <NavLink
              key={item.to}
              to={item.to}
              end={item.end}
              title={collapsed ? item.label : undefined}
              aria-label={collapsed ? item.label : undefined}
              aria-current={item.on ? "page" : undefined}
              className={cn(
                "flex min-h-11 items-center gap-3 rounded-xl px-3 text-sm font-medium transition active:scale-[0.98]",
                collapsed && "justify-center",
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
                <span className="flex flex-1 items-center justify-between">
                  {item.label}
                  {showBadge && (
                    <span className="rounded-full bg-amber-500/20 px-1.5 py-0.5 text-[10px] font-medium text-amber-400">
                      Update
                    </span>
                  )}
                </span>
              )}
            </NavLink>
          )
        })}
      </nav>

      <ThemeToggle compact={collapsed} className={cn("mx-2 mb-1", collapsed && "px-0")} />

      <div
        title={collapsed ? (connState === "connected" ? "Connected" : connState === "reconnecting" ? "Reconnecting" : "Offline") : undefined}
        className={cn(
        "mx-2 mb-1 flex items-center gap-2 rounded-lg px-3 py-2 text-xs",
        collapsed && "justify-center",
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

      {awayModeStatus.state === "active" && (
        <div title={collapsed ? "Away Mode" : undefined} className={cn("mx-2 mb-1 flex items-center gap-2 rounded-lg px-3 py-2 text-xs text-blue-400", collapsed && "justify-center")}>
          <WifiIcon className="h-3.5 w-3.5 animate-pulse" />
          {!collapsed && (
            <span className="opacity-70">Away Mode</span>
          )}
        </div>
      )}

      {isAwake && (
        <div
          title={collapsed ? (status.state === "active" ? "Keeping awake" : "Waiting for archive...") : undefined}
          className={cn(
          "mx-2 mb-2 flex items-center gap-2 rounded-lg px-3 py-2 text-xs",
          collapsed && "justify-center",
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
      )}

      {authRequired && (
        <button
          onClick={logout}
          title={collapsed ? "Logout" : undefined}
          aria-label={collapsed ? "Logout" : undefined}
          className={cn(
            "mx-2 mb-1 flex items-center gap-2 rounded-lg px-3 py-2 text-xs text-slate-600 transition-colors hover:bg-white/5 hover:text-slate-400",
            collapsed && "justify-center"
          )}
        >
          <LogoutIcon className="h-3.5 w-3.5 shrink-0" />
          {!collapsed && <span>Logout</span>}
        </button>
      )}

      <button
        onClick={onToggle}
        className="absolute right-0 top-1/2 z-40 -translate-y-1/2 translate-x-1/2 flex h-6 w-6 items-center justify-center rounded-full border border-white/10 bg-slate-900 text-slate-500 shadow-lg transition-colors hover:bg-slate-800 hover:text-slate-300"
      >
        {collapsed ? <ChevronRightIcon className="h-3 w-3" /> : <ChevronLeftIcon className="h-3 w-3" />}
      </button>
      <SidebarDrift />
    </aside>
  )
}
