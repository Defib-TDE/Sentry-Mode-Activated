import { useEffect, useRef, useState } from "react"
import { APPEARANCE_EVENT, PRESETS, applyStoredAppearance, currentPreset, presetName, selectPreset, type PresetId } from "@/lib/appearance"
import { cn } from "@/lib/utils"

/** The theme control. It shows the current preset and opens five choices. */
export function ThemeToggle({ className, compact = false, menu = "down", hideLabel = false }: {
  className?: string
  compact?: boolean
  /** Sidebar sits at the bottom of the window, so its menu opens upward. */
  menu?: "down" | "up"
  /** Icon only. The collapsed sidebar has no room for the preset name. */
  hideLabel?: boolean
}) {
  const [open, setOpen] = useState(false)
  const [current, setCurrent] = useState<PresetId>("dark")
  const root = useRef<HTMLDivElement>(null)

  useEffect(() => {
    const sync = () => setCurrent(currentPreset())
    sync()
    window.addEventListener(APPEARANCE_EVENT, sync)
    return () => window.removeEventListener(APPEARANCE_EVENT, sync)
  }, [])

  useEffect(() => {
    if (!open) return
    const close = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false)
    }
    const onKey = (event: KeyboardEvent) => { if (event.key === "Escape") setOpen(false) }
    document.addEventListener("pointerdown", close)
    document.addEventListener("keydown", onKey)
    return () => {
      document.removeEventListener("pointerdown", close)
      document.removeEventListener("keydown", onKey)
    }
  }, [open])

  return (
    <div ref={root} className={cn("relative", className)}>
      <button
        type="button"
        className={cn(
          "inline-flex min-h-11 items-center justify-center gap-1.5 rounded-xl px-3 text-sm font-medium text-slate-200 transition hover:bg-white/10 active:scale-[0.97]",
          compact && "px-2 text-xs",
        )}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`Appearance, ${presetName(current)}`}
        onClick={() => setOpen((value) => !value)}
      >
        <span className="h-2.5 w-2.5 rounded-full border border-white/30" style={{ background: PRESETS.find((preset) => preset.id === current)?.swatch }} />
        {!hideLabel && presetName(current)}
      </button>
      {open && (
        <div
          role="menu"
          aria-label="Appearance presets"
          className={cn(
            "absolute z-[800] w-52 rounded-2xl border border-white/10 bg-slate-950/95 p-1.5 shadow-2xl backdrop-blur-xl",
            menu === "up" ? "bottom-full left-0 mb-2" : "right-0 top-full mt-2",
          )}
        >
          {PRESETS.map((preset) => {
            const selected = preset.id === current
            return (
              <button
                key={preset.id}
                type="button"
                role="menuitemradio"
                aria-checked={selected}
                className={cn(
                  "flex min-h-11 w-full items-center gap-3 rounded-xl px-2.5 text-left text-sm text-slate-100 transition hover:bg-white/10",
                  selected && "bg-white/10",
                )}
                onClick={() => { selectPreset(preset.id); setOpen(false) }}
              >
                <span className="h-7 w-7 shrink-0 rounded-lg border border-white/15" style={{ background: preset.swatch }} />
                <span className="flex-1">{preset.name}</span>
                {selected && <span className="text-xs text-slate-400">On</span>}
              </button>
            )
          })}
        </div>
      )}
    </div>
  )
}

/** Applies a stored look before the first screen, so nothing flashes the default and then jumps. */
export function bootAppearance() {
  applyStoredAppearance()
}
