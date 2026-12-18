import { useEffect, useState } from "react"
import { RowButton, SettingRow } from "@/components/settings/rows/SettingsRows"
import { RowSegmented } from "@/components/settings/rows/RowControls"
import {
  ACCENTS, APPEARANCE_EVENT, DEFAULT_DESIGN, accentById, currentDesign, hueFromHex,
  resetDesign, selectAccent, selectCustomHue, selectDesign, userAccentId, type Design,
} from "@/lib/appearance"

function swatch(hue: number, chroma: number): string {
  return `oklch(0.68 ${chroma} ${hue})`
}

export function AccentRow() {
  const [chosen, setChosen] = useState<string | null>(null)
  useEffect(() => {
    const sync = () => setChosen(userAccentId())
    sync()
    window.addEventListener(APPEARANCE_EVENT, sync)
    return () => window.removeEventListener(APPEARANCE_EVENT, sync)
  }, [])
  const custom = chosen?.startsWith("custom:") ? Number(chosen.slice("custom:".length)) : null
  const name = custom != null ? "Custom" : (accentById(chosen ?? "electric")?.name ?? "Electric blue")

  return (
    <SettingRow id="accent-color" label="Accent color" hint={chosen && chosen !== "electric" ? name : "Electric blue, the default"}
      below={(
        <div className="pb-3">
          <div className="grid grid-cols-6 gap-2 sm:grid-cols-8" role="listbox" aria-label="Accent colors">
            {ACCENTS.map((accent) => {
              const selected = (chosen ?? "electric") === accent.id
              return (
                <button
                  key={accent.id}
                  type="button"
                  role="option"
                  aria-selected={selected}
                  aria-label={accent.builtIn ? `${accent.name}, default` : accent.name}
                  title={accent.name}
                  className="relative mx-auto h-9 w-9 rounded-full transition active:scale-95"
                  style={{ background: swatch(accent.hue, accent.chroma), boxShadow: selected ? "0 0 0 2px var(--color-slate-950), 0 0 0 4px var(--accent-on, #fff)" : undefined }}
                  onClick={() => selectAccent(accent.id)}
                />
              )
            })}
          </div>
          <label className="mt-3 flex items-center gap-2 text-xs text-slate-400">
            Custom
            <input
              type="color"
              aria-label="Custom accent color"
              className="h-8 w-12 cursor-pointer rounded-lg border border-white/10 bg-transparent"
              onChange={(event) => selectCustomHue(hueFromHex(event.target.value))}
            />
          </label>
        </div>
      )}
    >
      <span className="h-5 w-5 rounded-full border border-white/20" style={{ background: custom != null ? swatch(custom, 0.16) : swatch((accentById(chosen ?? "electric") ?? ACCENTS[0]).hue, (accentById(chosen ?? "electric") ?? ACCENTS[0]).chroma) }} />
    </SettingRow>
  )
}

export function CustomizeRows() {
  const [design, setDesign] = useState<Design>(DEFAULT_DESIGN)
  useEffect(() => {
    const sync = () => setDesign(currentDesign())
    sync()
    window.addEventListener(APPEARANCE_EVENT, sync)
    return () => window.removeEventListener(APPEARANCE_EVENT, sync)
  }, [])
  const changed = design.radius !== "round" || design.card !== "frosted" || design.density !== "comfortable" || design.font !== "m"

  return (
    <>
      <SettingRow id="corner-roundness" label="Corner roundness">
        <RowSegmented label="Corner roundness" value={design.radius}
          options={[{ value: "sharp", label: "Sharp" }, { value: "medium", label: "Medium" }, { value: "round", label: "Round" }]}
          onChange={(next) => { if (next === "sharp" || next === "medium" || next === "round") selectDesign({ radius: next }) }} />
      </SettingRow>
      <SettingRow id="card-style" label="Card style">
        <RowSegmented label="Card style" value={design.card}
          options={[{ value: "frosted", label: "Frosted" }, { value: "solid", label: "Solid" }]}
          onChange={(next) => { if (next === "frosted" || next === "solid") selectDesign({ card: next }) }} />
      </SettingRow>
      <SettingRow id="density" label="Density">
        <RowSegmented label="Density" value={design.density}
          options={[{ value: "comfortable", label: "Comfortable" }, { value: "compact", label: "Compact" }]}
          onChange={(next) => { if (next === "comfortable" || next === "compact") selectDesign({ density: next }) }} />
      </SettingRow>
      <SettingRow id="font-size" label="Font size">
        <RowSegmented label="Font size" value={design.font}
          options={[{ value: "s", label: "S" }, { value: "m", label: "M" }, { value: "l", label: "L" }]}
          onChange={(next) => { if (next === "s" || next === "m" || next === "l") selectDesign({ font: next }) }} />
      </SettingRow>
      <SettingRow id="reset-design" label="Reset">
        <RowButton disabled={!changed} onClick={() => resetDesign()}>Reset to default</RowButton>
      </SettingRow>
    </>
  )
}
