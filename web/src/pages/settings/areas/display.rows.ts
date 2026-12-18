import type { SearchRow } from "@/lib/settings/search"

export const rows: SearchRow[] = [
  { id: "measurement-system", label: "Measurement system", group: "Units", keywords: "metric imperial units" },
  { id: "TEMPERATURE_UNIT", label: "Temperature", group: "Units", keywords: "celsius fahrenheit metric imperial units" },
  { id: "DRIVE_MAP_UNIT", label: "Distance", group: "Units", keywords: "km mi kilometres miles metric imperial units" },
  { id: "PRESSURE_UNIT", label: "Tire pressure", group: "Units", keywords: "psi bar tyre units" },
  { id: "TIRE_PSI_BANDS", label: "Tire pressure ranges", group: "Units", keywords: "psi bar tyre bands optimal unsafe cybertruck" },
  { id: "accent-color", label: "Accent color", group: "Accent", keywords: "color palette blue theme" },
  { id: "corner-roundness", label: "Corner roundness", group: "Customize", keywords: "sharp medium round radius" },
  { id: "card-style", label: "Card style", group: "Customize", keywords: "solid frosted glass" },
  { id: "density", label: "Density", group: "Customize", keywords: "compact comfortable spacing" },
  { id: "font-size", label: "Font size", group: "Customize", keywords: "type small medium large" },
  { id: "reset-design", label: "Reset", group: "Customize", keywords: "default restore" },
  { id: "TIME_ZONE", label: "Time zone", group: "Region", keywords: "timezone clock detect automatically" },
  { id: "holiday_theme", label: "Holiday theme", group: "Appearance", keywords: "christmas snow festive decorations season" },
  { id: "SYSTEM_TEMPERATURE_UNIT", label: "Pi temperatures", group: "Advanced", keywords: "system cpu celsius fahrenheit" },
]
