/** Dashboard controls the Driver key can send. Lock and remote start are not here. */

export interface QuickControl {
  id: string
  label: string
  /** Opens a sheet instead of sending one command. */
  sheet?: "climate" | "sentry" | "port" | "windows" | "frunk" | "trunk" | "flash" | "honk" | "charging" | "media" | "wake" | "schedule"
  park?: boolean
}

export const QUICK_CATALOG: QuickControl[] = [
  { id: "climate", label: "Climate", sheet: "climate" },
  { id: "charge_port", label: "Charge port", sheet: "port" },
  { id: "sentry", label: "Sentry", sheet: "sentry" },
  { id: "windows", label: "Vent windows", sheet: "windows", park: true },
  { id: "frunk", label: "Frunk", sheet: "frunk", park: true },
  { id: "flash", label: "Flash lights", sheet: "flash" },
  { id: "trunk", label: "Trunk", sheet: "trunk", park: true },
  { id: "honk", label: "Honk", sheet: "honk" },
  { id: "charging", label: "Charging", sheet: "charging" },
  { id: "media", label: "Media", sheet: "media" },
  { id: "wake", label: "Wake", sheet: "wake" },
  { id: "schedule", label: "Schedules", sheet: "schedule" },
]

export const QUICK_DEFAULT = ["climate", "charge_port", "sentry", "windows", "frunk", "flash"]

export const QUICK_PREFERENCE = "car_quick_controls"

export function knownQuickIds(ids: unknown): string[] {
  if (!Array.isArray(ids)) return [...QUICK_DEFAULT]
  const allowed = new Set(QUICK_CATALOG.map((item) => item.id))
  const next = ids.filter((id): id is string => typeof id === "string" && allowed.has(id))
  return next.length ? next : [...QUICK_DEFAULT]
}

export function controlById(id: string): QuickControl | undefined {
  return QUICK_CATALOG.find((item) => item.id === id)
}
