import { Link } from "react-router-dom"
import { FolderOpenIcon, NotificationsActiveIcon, ReceiptLongIcon, SettingsIcon, SmartToyIcon, Terminal2Icon, VitalSignsIcon, GroupIcon } from "@/components/icons"
import { useCommunityPrefs } from "@/hooks/useCommunityPrefs"
import { ThemeToggle } from "@/components/layout/ThemeToggle"

const LINKS = [
  { to: "/notifications", label: "Notifications", detail: "History and how you're reached", icon: NotificationsActiveIcon },
  { to: "/logs", label: "Logs", detail: "What the Pi has been doing", icon: ReceiptLongIcon },
  { to: "/files", label: "Library", detail: "Files and snapshots", icon: FolderOpenIcon },
  { to: "/health", label: "System health", detail: "Power, the USB gadget, and the SSD", icon: VitalSignsIcon },
  { to: "/settings", label: "Settings", detail: "Footage, car, display, and updates", icon: SettingsIcon },
  { to: "/terminal", label: "Terminal", detail: "A shell on the Pi", icon: Terminal2Icon },
  { to: "/support", label: "Support", detail: "Help with this device", icon: SmartToyIcon },
]

export default function More() {
  const { mode } = useCommunityPrefs()
  const community = mode === "none" ? null : mode === "wraps-only" ? "Wraps" : mode === "chimes-only" ? "Lock chimes" : "Community"
  return (
    <div className="space-y-4">
      <div className="flex items-end justify-between gap-3">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight text-slate-50">More</h1>
          <p className="mt-1 text-sm text-slate-400">The rest of Sentry USB, out of the main row.</p>
        </div>
        <ThemeToggle />
      </div>
      <p className="glass-card px-4 py-3 text-sm text-slate-300">
        Add Sentry USB to your home screen from the browser share menu. It opens full screen on this Wi-Fi or the Pi hotspot, and shows an offline page when the Pi cannot be reached.
      </p>
      <ul className="grid gap-2 sm:grid-cols-2">
        {LINKS.map((item) => (
          <li key={item.to}>
            <Link to={item.to} className="glass-card flex min-h-11 items-center gap-3 p-4 transition active:scale-[0.99] hover:bg-white/[0.04]">
              <item.icon className="h-5 w-5 shrink-0 text-slate-300" />
              <span>
                <span className="block text-sm font-medium text-slate-100">{item.label}</span>
                <span className="block text-xs text-slate-500">{item.detail}</span>
              </span>
            </Link>
          </li>
        ))}
        {community && (
          <li>
            <Link to="/community" className="glass-card flex min-h-11 items-center gap-3 p-4 transition active:scale-[0.99] hover:bg-white/[0.04]">
              <GroupIcon className="h-5 w-5 shrink-0 text-slate-300" />
              <span>
                <span className="block text-sm font-medium text-slate-100">{community}</span>
                <span className="block text-xs text-slate-500">Wraps and lock chimes</span>
              </span>
            </Link>
          </li>
        )}
      </ul>
    </div>
  )
}
