/** Look choices kept in this browser. They never touch sentryusb.conf. */

export type PresetId = "dark" | "black" | "light" | "midnight" | "graphite"
export type Radius = "sharp" | "medium" | "round"
export type CardStyle = "frosted" | "solid"
export type Density = "comfortable" | "compact"
export type FontSize = "s" | "m" | "l"

export interface Accent {
  id: string
  name: string
  hue: number
  chroma: number
  /** Dark lettering on the accent, for yellows and other light colors. */
  darkText: boolean
  /** The blue the app ships with. */
  builtIn?: boolean
}

export interface Preset {
  id: PresetId
  name: string
  /** Page color shown in the menu. */
  swatch: string
  /** Used only when the person has not chosen an accent themselves. */
  accent: string
}

export interface Design {
  radius: Radius
  card: CardStyle
  density: Density
  font: FontSize
}

const THEME_KEY = "sentryusb-theme"
const ACCENT_KEY = "sentryusb-accent"
const DESIGN_KEY = "sentryusb-design"
export const APPEARANCE_EVENT = "sentryusb-appearance"

/** Today's electric blue, first, and marked as the default. */
export const ACCENTS: Accent[] = [
  { id: "electric", name: "Electric blue", hue: 255, chroma: 0.17, darkText: false, builtIn: true },
  { id: "sky", name: "Sky", hue: 230, chroma: 0.14, darkText: false },
  { id: "cyan", name: "Cyan", hue: 205, chroma: 0.12, darkText: true },
  { id: "teal", name: "Teal", hue: 180, chroma: 0.12, darkText: false },
  { id: "green", name: "Green", hue: 150, chroma: 0.14, darkText: true },
  { id: "mint", name: "Mint", hue: 165, chroma: 0.1, darkText: true },
  { id: "lime", name: "Lime", hue: 128, chroma: 0.15, darkText: true },
  { id: "chartreuse", name: "Chartreuse", hue: 110, chroma: 0.14, darkText: true },
  { id: "gold", name: "Gold", hue: 88, chroma: 0.14, darkText: true },
  { id: "amber", name: "Amber", hue: 70, chroma: 0.15, darkText: true },
  { id: "orange", name: "Orange", hue: 50, chroma: 0.16, darkText: true },
  { id: "copper", name: "Copper", hue: 42, chroma: 0.12, darkText: false },
  { id: "coral", name: "Coral", hue: 30, chroma: 0.14, darkText: false },
  { id: "red", name: "Red", hue: 25, chroma: 0.17, darkText: false },
  { id: "crimson", name: "Crimson", hue: 15, chroma: 0.16, darkText: false },
  { id: "rose", name: "Rose", hue: 8, chroma: 0.14, darkText: false },
  { id: "pink", name: "Pink", hue: 350, chroma: 0.13, darkText: false },
  { id: "magenta", name: "Magenta", hue: 330, chroma: 0.16, darkText: false },
  { id: "purple", name: "Purple", hue: 305, chroma: 0.14, darkText: false },
  { id: "violet", name: "Violet", hue: 290, chroma: 0.15, darkText: false },
  { id: "indigo", name: "Indigo", hue: 275, chroma: 0.14, darkText: false },
  { id: "ice", name: "Ice", hue: 220, chroma: 0.08, darkText: true },
  { id: "steel", name: "Steel", hue: 240, chroma: 0.06, darkText: false },
  { id: "sand", name: "Sand", hue: 75, chroma: 0.08, darkText: true },
]

export const PRESETS: Preset[] = [
  { id: "black", name: "True black", swatch: "#000000", accent: "electric" },
  { id: "dark", name: "Dark", swatch: "#07090c", accent: "electric" },
  { id: "light", name: "Light", swatch: "#f3f5f8", accent: "electric" },
  { id: "midnight", name: "Midnight blue", swatch: "#070b18", accent: "indigo" },
  { id: "graphite", name: "Graphite", swatch: "#121417", accent: "steel" },
]

export const DEFAULT_DESIGN: Design = { radius: "round", card: "frosted", density: "comfortable", font: "m" }

const PRESET_IDS = new Set(PRESETS.map((preset) => preset.id))
const THEME_COLOR: Record<PresetId, string> = {
  dark: "#07090c", black: "#000000", light: "#f3f5f8", midnight: "#070b18", graphite: "#121417",
}

export function accentById(id: string | null | undefined): Accent | undefined {
  return ACCENTS.find((accent) => accent.id === id)
}

export function currentPreset(): PresetId {
  const value = document.documentElement.dataset.theme
  return PRESET_IDS.has(value as PresetId) ? value as PresetId : "dark"
}

export function presetName(id: PresetId = currentPreset()): string {
  return PRESETS.find((preset) => preset.id === id)?.name ?? "Dark"
}

function read(key: string): string | null {
  try { return localStorage.getItem(key) } catch { return null }
}

function write(key: string, value: string | null) {
  try {
    if (value == null) localStorage.removeItem(key)
    else localStorage.setItem(key, value)
  } catch { /* private mode */ }
}

/** The accent the person chose, or null when a preset may suggest one. */
export function userAccentId(): string | null {
  const stored = read(ACCENT_KEY)
  if (!stored || stored === "electric") return stored === "electric" ? "electric" : null
  if (stored.startsWith("custom:")) return stored
  return accentById(stored) ? stored : null
}

export function currentDesign(): Design {
  try {
    const parsed = JSON.parse(read(DESIGN_KEY) ?? "") as Partial<Design>
    return {
      radius: parsed.radius === "sharp" || parsed.radius === "medium" ? parsed.radius : "round",
      card: parsed.card === "solid" ? "solid" : "frosted",
      density: parsed.density === "compact" ? "compact" : "comfortable",
      font: parsed.font === "s" || parsed.font === "l" ? parsed.font : "m",
    }
  } catch {
    return { ...DEFAULT_DESIGN }
  }
}

function paintAccent(accent: Accent | null) {
  const root = document.documentElement
  const keys = ["--color-accent", "--color-accent-hover", "--accent-on",
    "--color-blue-50", "--color-blue-100", "--color-blue-200", "--color-blue-300", "--color-blue-400",
    "--color-blue-500", "--color-blue-600", "--color-blue-700", "--color-blue-800", "--color-blue-900", "--color-blue-950"]
  if (!accent) {
    for (const key of keys) root.style.removeProperty(key)
    return
  }
  const { hue, chroma } = accent
  const tone = (lightness: number, amount = chroma) => `oklch(${lightness} ${amount} ${hue})`
  root.style.setProperty("--color-accent", tone(0.68))
  root.style.setProperty("--color-accent-hover", tone(0.76, chroma * 0.9))
  root.style.setProperty("--accent-on", accent.darkText ? "#0c1116" : "#ffffff")
  root.style.setProperty("--color-blue-50", tone(0.97, chroma * 0.12))
  root.style.setProperty("--color-blue-100", tone(0.93, chroma * 0.24))
  root.style.setProperty("--color-blue-200", tone(0.88, chroma * 0.45))
  root.style.setProperty("--color-blue-300", tone(0.8, chroma * 0.7))
  root.style.setProperty("--color-blue-400", tone(0.74, chroma * 0.88))
  root.style.setProperty("--color-blue-500", tone(0.62))
  root.style.setProperty("--color-blue-600", tone(0.54, chroma * 0.94))
  root.style.setProperty("--color-blue-700", tone(0.46, chroma * 0.82))
  root.style.setProperty("--color-blue-800", tone(0.36, chroma * 0.6))
  root.style.setProperty("--color-blue-900", tone(0.28, chroma * 0.4))
  root.style.setProperty("--color-blue-950", tone(0.2, chroma * 0.3))
}

function paintDesign(design: Design) {
  const root = document.documentElement
  const set = (name: string, value: string, fallback: string) => {
    if (value === fallback) root.removeAttribute(name)
    else root.dataset[name] = value
  }
  set("radius", design.radius, "round")
  set("card", design.card, "frosted")
  set("density", design.density, "comfortable")
  set("font", design.font, "m")
}

function resolvedAccent(preset: PresetId): Accent | null {
  const chosen = userAccentId()
  if (chosen == null) {
    const suggested = PRESETS.find((item) => item.id === preset)?.accent
    return suggested && suggested !== "electric" ? accentById(suggested) ?? null : null
  }
  if (chosen === "electric") return null
  if (chosen.startsWith("custom:")) {
    const hue = Number(chosen.slice("custom:".length))
    if (!Number.isFinite(hue)) return null
    return { id: chosen, name: "Custom", hue, chroma: 0.16, darkText: hue >= 55 && hue <= 140 }
  }
  return accentById(chosen) ?? null
}

function publish() {
  window.dispatchEvent(new Event(APPEARANCE_EVENT))
}

export function applyStoredAppearance() {
  const query = new URLSearchParams(location.search).get("theme")
  const preset: PresetId = PRESET_IDS.has(query as PresetId) ? query as PresetId : currentPreset()
  document.documentElement.dataset.theme = preset
  document.querySelector('meta[name="theme-color"]')?.setAttribute("content", THEME_COLOR[preset])
  const accentQuery = new URLSearchParams(location.search).get("accent")
  if (accentQuery && (accentById(accentQuery) || accentQuery.startsWith("custom:"))) {
    write(ACCENT_KEY, accentQuery)
  }
  paintAccent(resolvedAccent(preset))
  paintDesign(currentDesign())
}

export function selectPreset(id: PresetId) {
  document.documentElement.dataset.theme = id
  write(THEME_KEY, id)
  document.querySelector('meta[name="theme-color"]')?.setAttribute("content", THEME_COLOR[id])
  paintAccent(resolvedAccent(id))
  publish()
}

/** A swatch from the palette. The built-in blue is still a choice, so a preset does not replace it. */
export function selectAccent(id: string) {
  write(ACCENT_KEY, id)
  paintAccent(resolvedAccent(currentPreset()))
  publish()
}

export function selectCustomHue(hue: number) {
  const wrapped = ((Math.round(hue) % 360) + 360) % 360
  write(ACCENT_KEY, `custom:${wrapped}`)
  paintAccent(resolvedAccent(currentPreset()))
  publish()
}

export function selectDesign(patch: Partial<Design>) {
  const next = { ...currentDesign(), ...patch }
  const stored = next.radius === "round" && next.card === "frosted" && next.density === "comfortable" && next.font === "m"
    ? null
    : JSON.stringify(next)
  write(DESIGN_KEY, stored)
  paintDesign(next)
  publish()
}

export function resetDesign() {
  write(DESIGN_KEY, null)
  paintDesign(DEFAULT_DESIGN)
  publish()
}

/** Rough hue from a color-input value, enough to drive the accent scale. */
export function hueFromHex(hex: string): number {
  const match = /^#?([0-9a-f]{6})$/i.exec(hex.trim())
  if (!match) return 255
  const value = Number.parseInt(match[1], 16)
  const r = (value >> 16) & 255
  const g = (value >> 8) & 255
  const b = value & 255
  const max = Math.max(r, g, b)
  const min = Math.min(r, g, b)
  const delta = max - min
  if (delta === 0) return 255
  const hue = max === r ? ((g - b) / delta) % 6 : max === g ? (b - r) / delta + 2 : (r - g) / delta + 4
  return Math.round(((hue * 60) + 360) % 360)
}
