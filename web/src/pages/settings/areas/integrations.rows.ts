import type { SearchRow } from "@/lib/settings/search"

export const rows: SearchRow[] = [
  {
    id: "home-assistant", label: "Let Home Assistant read this Sentry USB",
    hint: "It can't see the car's location.", group: "Home Assistant", keywords: "integration ha",
  },
  { id: "home-assistant-charging", label: "Control charging", hint: "Limit, current, port, start and stop", group: "Home Assistant", keywords: "ha permission charge limit amps charge port" },
  { id: "home-assistant-climate", label: "Control climate", hint: "On, off and temperature", group: "Home Assistant", keywords: "ha permission preheat precondition hvac" },
  { id: "home-assistant-sentry", label: "Control Sentry Mode", group: "Home Assistant", keywords: "ha permission sentry" },
  { id: "home-assistant-connections", label: "Connections", group: "Home Assistant", keywords: "revoke signed in" },
  { id: "fleet-bridge", label: "Bridge", group: "Remote fallback", keywords: "fleet remote off url" },
  { id: "fleet-bridge-enabled", label: "Use the bridge", group: "Remote fallback", keywords: "enable remote" },
  { id: "fleet-bridge-url", label: "Bridge address", group: "Remote fallback", keywords: "url secret" },
  { id: "community-wraps", label: "Wraps & License Plates", group: "Community", keywords: "community features tab" },
  { id: "community-chimes", label: "Lock Chimes", group: "Community", keywords: "community features sounds lock sound" },
]
