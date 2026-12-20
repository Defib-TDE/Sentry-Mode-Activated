/** How long the control may say it is changing before the old state returns. */
export const CONFIRM_LIMIT_MS = 30_000
/** Immediate, then 2s, 5s, 10s, then a slower check before the 30s give-up. */
export const CONFIRM_DELAYS_MS = [2_000, 5_000, 10_000, 20_000]
/** Honk, flash, media and wake have nothing to read back. */
export const STATELESS_SENT_MS = 2_000

export type WatchKind =
  | "climate" | "sentry" | "port" | "temp"
  | "windows" | "frunk" | "trunk" | "charge" | "limit" | "amps"
  | "seat" | "cool" | "wheel" | "defrost" | "keeper" | "overheat" | "auto" | "volume" | "schedule"

export function pendingLabel(kind: WatchKind, expectOn: boolean): string {
  if (kind === "temp") return "Setting…"
  if (kind === "port") return expectOn ? "Opening…" : "Closing…"
  if (kind === "windows") return expectOn ? "Venting…" : "Closing…"
  if (kind === "frunk" || kind === "trunk") return "Opening…"
  if (kind === "charge") return expectOn ? "Starting…" : "Stopping…"
  if (kind === "limit" || kind === "amps" || kind === "seat" || kind === "cool" || kind === "keeper" || kind === "overheat") return "Setting…"
  return expectOn ? "Turning on…" : "Turning off…"
}

export function timedOut(started: number, now: number): boolean {
  return now - started >= CONFIRM_LIMIT_MS
}

export function climateConfirmed(hvacOn: boolean | null | undefined, expectOn: boolean): boolean {
  return hvacOn === expectOn
}

export function sentryConfirmed(mode: string | null | undefined, expectOn: boolean): boolean {
  if (!mode) return false
  const value = mode.toLowerCase()
  if (value === "unknown" || value === "absent") return false
  return (value !== "off") === expectOn
}

export function portConfirmed(open: boolean | null | undefined, expectOpen: boolean): boolean {
  return open === expectOpen
}

export function tempConfirmed(actual: number | null | undefined, expectC: number): boolean {
  return actual != null && Math.abs(actual - expectC) <= 0.2
}

export function flagConfirmed(actual: boolean | null | undefined, expect: boolean): boolean {
  return actual === expect
}

export function numberConfirmed(actual: number | null | undefined, expect: number): boolean {
  return actual != null && Math.round(actual) === Math.round(expect)
}

export function modeConfirmed(actual: string | null | undefined, expect: string): boolean {
  return actual != null && actual === expect
}

export function chargingConfirmed(charging: boolean | null | undefined, expectOn: boolean): boolean {
  return charging === expectOn
}
