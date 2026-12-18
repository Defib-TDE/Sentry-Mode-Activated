/** How long the control may say it is changing before the old state returns. */
export const CONFIRM_LIMIT_MS = 30_000
/** How often to ask again while a command is waiting to be confirmed. */
export const CONFIRM_POLL_MS = 2_000

export type WatchKind = "climate" | "sentry" | "port" | "temp"

export function pendingLabel(kind: WatchKind, expectOn: boolean): string {
  if (kind === "temp") return "Setting…"
  if (kind === "port") return expectOn ? "Opening…" : "Closing…"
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
