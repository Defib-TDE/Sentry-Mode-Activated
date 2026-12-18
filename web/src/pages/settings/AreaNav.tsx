import type { RefObject } from "react"
import { Link } from "react-router-dom"
import { SearchIcon } from "@/components/icons"
import type { AreaId } from "@/lib/settings/areas"
import { cn } from "@/lib/utils"
import { AREAS, type AreaDef } from "./registry"

const EVERYDAY: AreaId[] = ["footage", "car", "display", "updates"]
const ADVANCED: AreaId[] = ["network", "integrations", "security", "system"]

interface Props {
  /** The open area; none while searching, or on a phone's list screen. */
  selected: AreaId | null
  summaries: Record<AreaId, string>
  /** Staged changes waiting in each area. */
  pendingCounts: Partial<Record<AreaId, number>>
  query: string
  onQuery: (query: string) => void
  onSelect: (area: AreaId) => void
  searchRef: RefObject<HTMLInputElement | null>
  /** Leaves the areas out, for a phone showing search results. */
  searchOnly?: boolean
}

/** The left pane: the search box and the nine areas. */
export function AreaNav({ selected, summaries, pendingCounts, query, onQuery, onSelect, searchRef, searchOnly }: Props) {
  return (
    <nav aria-label="Settings areas" className="flex flex-col gap-[3px]">
      <label className="mb-2 flex items-center gap-2 rounded-[11px] border border-[#1e242f] bg-slate-900 px-3 py-[9px] focus-within:border-accent/50">
        <SearchIcon className="h-[15px] w-[15px] shrink-0 text-slate-600" />
        <input ref={searchRef} type="search" value={query} onChange={(event) => onQuery(event.target.value)}
          onKeyDown={(event) => { if (event.key === "Escape" && query) { event.stopPropagation(); onQuery("") } }}
          placeholder="Search settings" aria-label="Search settings" autoComplete="off"
          className="t-md min-w-0 flex-1 appearance-none border-0 bg-transparent outline-none placeholder:text-slate-600 [&::-webkit-search-cancel-button]:hidden" />
        <kbd className="t-mono rounded-[5px] border border-[#1e242f] px-[5px] py-px text-[11px] text-slate-600">/</kbd>
      </label>
      {!searchOnly && (
        <>
          {EVERYDAY.map((id) => <AreaButton key={id} area={areaById(id)} selected={selected} count={pendingCounts[id] ?? 0} summary={summaries[id]} onSelect={onSelect} />)}
          <Link to="/notifications" className="flex min-h-11 w-full items-center gap-2.5 rounded-[11px] px-[9px] py-2 text-left transition-colors hover:bg-white/[0.03]">
            <span className="halo-amber inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[9px]">
              <NotificationsGlyph />
            </span>
            <span className="min-w-0 flex-1">
              <span className="t-md block font-medium">Notifications</span>
              <span className="t-xs block truncate">Open the notifications page</span>
            </span>
          </Link>
          <p className="px-[9px] pb-1 pt-3 text-[11px] font-semibold uppercase tracking-wide text-slate-500">Advanced</p>
          {ADVANCED.map((id) => <AreaButton key={id} area={areaById(id)} selected={selected} count={pendingCounts[id] ?? 0} summary={summaries[id]} onSelect={onSelect} />)}
        </>
      )}
    </nav>
  )
}

function areaById(id: AreaId): AreaDef {
  return AREAS.find((area) => area.id === id) ?? AREAS[0]
}

function NotificationsGlyph() {
  const area = areaById("notifications")
  return <area.icon className="h-4 w-4" />
}

function AreaButton({ area, selected, count, summary, onSelect }: {
  area: AreaDef
  selected: AreaId | null
  count: number
  summary: string
  onSelect: (area: AreaId) => void
}) {
  const on = area.id === selected
  return (
    <button type="button" aria-current={on ? "page" : undefined} onClick={() => onSelect(area.id)}
      className={cn(
        "flex min-h-11 w-full items-center gap-2.5 rounded-[11px] px-[9px] py-2 text-left transition-colors active:scale-[0.99]",
        on ? "bg-slate-700 shadow-[0_0_0_1px_#1e242f]" : "hover:bg-white/[0.03]",
      )}>
      <span className={cn(`halo-${area.halo}`, "inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[9px]")}>
        <area.icon className="h-4 w-4" />
      </span>
      <span className="min-w-0 flex-1">
        <span className="t-md block font-medium">{area.name}</span>
        <span className="t-xs block truncate">{summary || " "}</span>
      </span>
      {count > 0 && (
        <span aria-label={`${count} change${count === 1 ? "" : "s"} to apply`}
          className="grid h-[17px] min-w-[17px] place-items-center rounded-full bg-amber-400 px-[5px] text-[10px] font-bold text-[#1a1200]">
          {count}
        </span>
      )}
    </button>
  )
}
