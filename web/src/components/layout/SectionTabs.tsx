import { NavLink } from "react-router-dom"
import { cn } from "@/lib/utils"

export function SectionTabs({ label, tabs }: { label: string; tabs: Array<{ to: string; label: string; end?: boolean }> }) {
  return (
    <div role="tablist" aria-label={label} className="mb-4 flex gap-1 overflow-x-auto rounded-2xl border border-white/10 bg-white/[0.04] p-1">
      {tabs.map((tab) => (
        <NavLink
          key={tab.to}
          to={tab.to}
          end={tab.end}
          role="tab"
          className={({ isActive }) => cn(
            "min-h-11 flex-1 whitespace-nowrap rounded-xl px-3 py-2 text-center text-sm font-medium transition active:scale-[0.98]",
            isActive ? "bg-white/15 text-slate-50 shadow-sm" : "text-slate-400 hover:text-slate-200",
          )}
        >
          {tab.label}
        </NavLink>
      ))}
    </div>
  )
}

export function TripsTabs() {
  return (
    <SectionTabs label="Trips" tabs={[
      { to: "/drives", label: "Drives", end: true },
      { to: "/charging", label: "Charging", end: true },
      { to: "/safety", label: "Safety" },
      { to: "/fsd", label: "FSD" },
    ]} />
  )
}

export function LibraryTabs() {
  return (
    <SectionTabs label="Library" tabs={[
      { to: "/files", label: "Files" },
      { to: "/snapshots", label: "Snapshots" },
    ]} />
  )
}
