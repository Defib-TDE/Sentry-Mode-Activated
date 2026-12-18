import { useRef, useState } from "react"
import { EditIcon } from "@/components/icons"
import {
  DEFAULT_FAVORITES_F, MAX_FAVORITES, cToFavoriteF, favoriteLabel, favoriteToC, labelToFavoriteF, loadFavorites, saveFavorites,
} from "@/lib/climateFavorites"

/** Favorite temperatures. A tap only fills the sheet. Confirm still sends the command. */
export function ClimateFavorites({
  tempF, unitsLoaded, cabinC, onPick,
}: {
  tempF: boolean
  unitsLoaded: boolean
  cabinC: number
  onPick: (celsius: number) => void
}) {
  const [favorites, setFavorites] = useState<number[]>(() => loadFavorites())
  const [editing, setEditing] = useState(false)
  const held = useRef(false)
  const timer = useRef<number | null>(null)

  function commit(next: number[]) {
    setFavorites(saveFavorites(next))
  }

  function pick(fahrenheit: number) {
    if (held.current) {
      held.current = false
      return
    }
    onPick(favoriteToC(fahrenheit))
  }

  function hold(index: number) {
    if (!unitsLoaded) return
    held.current = true
    commit(favorites.map((value, i) => i === index ? cToFavoriteF(cabinC) : value))
  }

  return (
    <div className="mt-5">
      <div className="mb-2 flex min-h-11 items-center gap-2">
        <div className="flex min-w-0 flex-1 gap-2">
          {favorites.map((fahrenheit, index) => {
            const label = favoriteLabel(fahrenheit, tempF)
            const selected = unitsLoaded && Math.abs(favoriteToC(fahrenheit) - cabinC) < 0.3
            return editing ? (
              <input
                key={index}
                inputMode="numeric"
                aria-label={`Favorite ${index + 1}`}
                defaultValue={String(label)}
                className="h-11 w-full min-w-0 rounded-full border border-white/10 bg-white/5 text-center text-sm font-semibold tabular-nums text-slate-50"
                onBlur={(event) => {
                  const parsed = Number(event.target.value)
                  if (!Number.isFinite(parsed)) return
                  commit(favorites.map((value, i) => i === index ? labelToFavoriteF(parsed, tempF) : value))
                }}
              />
            ) : (
              <button
                key={index}
                type="button"
                className={`h-11 min-w-0 flex-1 rounded-full text-sm font-semibold tabular-nums transition active:scale-95 ${selected ? "bg-blue-500 text-white" : "bg-white/10 text-slate-100"}`}
                onPointerDown={() => {
                  held.current = false
                  timer.current = window.setTimeout(() => hold(index), 450)
                }}
                onPointerUp={() => { if (timer.current) window.clearTimeout(timer.current) }}
                onPointerLeave={() => { if (timer.current) window.clearTimeout(timer.current) }}
                onClick={() => pick(fahrenheit)}
              >
                {label}°
              </button>
            )
          })}
        </div>
        <button
          type="button"
          aria-label={editing ? "Done editing favorites" : "Edit favorites"}
          aria-pressed={editing}
          className="flex h-11 w-11 shrink-0 items-center justify-center rounded-full bg-white/10 text-slate-200"
          onClick={() => setEditing((value) => !value)}
        >
          {editing ? <span className="text-xs font-semibold">Done</span> : <EditIcon className="h-4 w-4" />}
        </button>
      </div>
      {editing && (
        <div className="mb-1 flex items-center justify-between gap-2">
          {favorites.length < MAX_FAVORITES ? (
            <button type="button" className="min-h-11 rounded-full px-3 text-sm text-slate-300" onClick={() => commit([...favorites, 70])}>Add</button>
          ) : <span />}
          <button type="button" className="min-h-11 rounded-full px-3 text-sm text-slate-400" onClick={() => { commit(DEFAULT_FAVORITES_F); setEditing(false) }}>Reset</button>
        </div>
      )}
    </div>
  )
}
