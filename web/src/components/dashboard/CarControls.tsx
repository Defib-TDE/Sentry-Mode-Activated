import { useState, type ReactNode } from "react"
import { createPortal } from "react-dom"
import { useUnits } from "@/lib/units"
import { ClimateFavorites } from "@/components/dashboard/ClimateFavorites"

type Command = "climate_on" | "climate_off" | "set_temp" | "sentry_on" | "sentry_off" | "charge_port_open" | "charge_port_close"
type Sheet = "climate" | "sentry" | "port" | null

const C_MIN = 15
const C_MAX = 28

function sentryKind(mode: string | null | undefined): "on" | "off" | null {
  if (!mode) return null
  const value = mode.toLowerCase()
  if (value === "off") return "off"
  if (value === "unknown" || value === "absent") return null
  if (["on", "idle", "armed", "aware", "panic", "quiet"].includes(value)) return "on"
  return null
}

function cToF(c: number): number {
  return Math.round((c * 9) / 5 + 32)
}

function fToC(f: number): number {
  return Math.round(((f - 32) * 5) / 9 * 10) / 10
}

export function CarControls({
  hvacOn,
  sentryMode,
  portOpen,
  setpointC,
}: {
  hvacOn: boolean | null
  sentryMode: string | null
  portOpen: boolean | null
  setpointC: number | null
}) {
  const { tempF, loaded: unitsLoaded } = useUnits()
  const sentry = sentryKind(sentryMode)
  const [sheet, setSheet] = useState<Sheet>(null)
  const [phase, setPhase] = useState<"ask" | "sending" | "sent" | "failed">("ask")
  const [note, setNote] = useState<string | null>(null)
  const initial = setpointC != null && Number.isFinite(setpointC) ? clampC(setpointC) : 21
  const [cabinC, setCabinC] = useState(initial)

  function open(next: Sheet) {
    setSheet(next)
    setPhase("ask")
    setNote(null)
    if (setpointC != null && Number.isFinite(setpointC)) setCabinC(clampC(setpointC))
  }

  // Units start unknown. Showing Celsius before the config is read
  // turns a Fahrenheit car into 22°C on the first open.
  const shown = !unitsLoaded ? null : tempF ? cToF(cabinC) : cabinC
  const unit = !unitsLoaded ? "" : tempF ? "°F" : "°C"

  function step(dir: -1 | 1) {
    if (!unitsLoaded) return
    if (tempF) {
      const next = cToF(cabinC) + dir
      setCabinC(clampC(fToC(next)))
    } else {
      setCabinC(clampC(Math.round((cabinC + dir * 0.5) * 10) / 10))
    }
  }

  async function send(command: Command) {
    setPhase("sending")
    setNote(null)
    try {
      const res = await fetch("/api/car/command", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ command, confirm: true, value: command === "set_temp" ? cabinC : undefined }),
      })
      const body = await res.json().catch(() => ({}))
      if (!res.ok) throw new Error(typeof body.error === "string" ? body.error : "The car did not accept that.")
      setPhase("sent")
      setNote("Sent. The next reading confirms it.")
    } catch (error) {
      setPhase("failed")
      setNote(error instanceof Error ? error.message : "Could not send that.")
    }
  }

  async function turnClimateOn() {
    setPhase("sending")
    setNote(null)
    try {
      const temp = await fetch("/api/car/command", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ command: "set_temp", confirm: true, value: cabinC }),
      })
      if (!temp.ok) {
        const body = await temp.json().catch(() => ({}))
        throw new Error(typeof body.error === "string" ? body.error : "The temperature was not accepted.")
      }
      const on = await fetch("/api/car/command", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ command: "climate_on", confirm: true }),
      })
      const body = await on.json().catch(() => ({}))
      if (!on.ok) throw new Error(typeof body.error === "string" ? body.error : "Climate did not turn on.")
      setPhase("sent")
      setNote("Sent. The next reading confirms it.")
    } catch (error) {
      setPhase("failed")
      setNote(error instanceof Error ? error.message : "Could not send that.")
    }
  }

  return (
    <section aria-label="Car controls" className="glass-card px-4 py-5 sm:px-6">
      <h2 className="sr-only">Controls</h2>
      <div className="flex items-start justify-around gap-2">
        <Control
          label="Climate"
          state={hvacOn == null ? null : hvacOn ? "On" : "Off"}
          active={hvacOn === true}
          icon={<ClimateIcon />}
          onClick={() => open("climate")}
        />
        <Control
          label="Sentry"
          state={sentry == null ? null : sentry === "on" ? "On" : "Off"}
          active={sentry === "on"}
          icon={<SentryIcon />}
          onClick={() => open("sentry")}
        />
        <Control
          label="Charge port"
          state={portOpen == null ? null : portOpen ? "Open" : "Closed"}
          active={portOpen === true}
          icon={<PortIcon />}
          onClick={() => open("port")}
        />
      </div>

      {sheet && createPortal(
        <div
          className="car-confirm-sheet fixed inset-x-0 top-0 z-[800] flex items-end justify-center bg-black/55 md:items-center md:p-6"
          style={{ bottom: "calc(4.25rem + env(safe-area-inset-bottom))" }}
          role="presentation"
          onClick={() => phase !== "sending" && setSheet(null)}
        >
          <div
            role="dialog"
            aria-modal="true"
            aria-labelledby="car-confirm-title"
            className="glass-card w-full rounded-t-3xl px-5 pb-5 pt-4 sm:max-w-md sm:rounded-3xl sm:p-6"
            onClick={(event) => event.stopPropagation()}
          >
            <div className="mx-auto mb-4 h-1 w-10 rounded-full bg-white/20 sm:hidden" />
            {sheet === "climate" && (
              <>
                <h3 id="car-confirm-title" className="text-xl font-semibold text-slate-50">
                  {hvacOn ? "Climate is on" : hvacOn === false ? "Climate is off" : "Climate"}
                </h3>
                <p className="mt-1 text-sm text-slate-400">
                  {hvacOn == null ? "The cabin state is unknown. " : hvacOn ? "The cabin is heating or cooling. " : "The cabin is idle. "}
                  This may wake the car.
                </p>
                <ClimateFavorites
                  tempF={tempF}
                  unitsLoaded={unitsLoaded}
                  cabinC={cabinC}
                  onPick={(celsius) => setCabinC(clampC(celsius))}
                />
                <div className="mt-4 flex items-center justify-center gap-6">
                  <Round label="Lower temperature" onClick={() => step(-1)}>−</Round>
                  <div className="min-w-[7rem] text-center">
                    <div className="text-5xl font-semibold tabular-nums tracking-tight text-slate-50">{shown == null ? "—" : formatTemp(shown)}</div>
                    <div className="mt-1 text-sm text-slate-400">{unit}</div>
                  </div>
                  <Round label="Raise temperature" onClick={() => step(1)}>+</Round>
                </div>
                <div className="mt-6 flex gap-2">
                  <button type="button" className="min-h-11 flex-1 rounded-full bg-white/10 text-sm font-medium text-slate-100" onClick={() => setSheet(null)}>Cancel</button>
                  {hvacOn ? (
                    <button type="button" disabled={phase === "sending"} className="min-h-11 flex-1 rounded-full bg-blue-500 text-sm font-semibold text-white disabled:opacity-60" onClick={() => void send("climate_off")}>
                      {phase === "sending" ? "Sending…" : "Turn off"}
                    </button>
                  ) : (
                    <button type="button" disabled={phase === "sending" || shown == null} className="min-h-11 flex-1 rounded-full bg-blue-500 text-sm font-semibold text-white disabled:opacity-60" onClick={() => void turnClimateOn()}>
                      {phase === "sending" ? "Sending…" : shown == null ? "Turn on" : `Turn on at ${formatTemp(shown)}${unit}`}
                    </button>
                  )}
                </div>
                {hvacOn && (
                  <button type="button" disabled={phase === "sending"} className="mt-2 min-h-11 w-full rounded-full text-sm font-medium text-blue-300 disabled:opacity-60" onClick={() => void send("set_temp")}>
                    {shown == null ? "Set temperature" : `Set ${formatTemp(shown)}${unit}`}
                  </button>
                )}
              </>
            )}
            {sheet === "sentry" && (
              <Confirm
                title={sentry === "on" ? "Turn Sentry off?" : "Turn Sentry on?"}
                detail={sentry == null
                  ? "Sentry state is unknown. Turning it on may wake the car."
                  : sentry === "on"
                    ? "The car will stop watching until you turn Sentry back on. This may wake the car."
                    : "Sentry will watch the car while it is parked. This may wake the car."}
                confirm={sentry === "on" ? "Turn off" : "Turn on"}
                phase={phase}
                note={note}
                onCancel={() => setSheet(null)}
                onConfirm={() => void send(sentry === "on" ? "sentry_off" : "sentry_on")}
              />
            )}
            {sheet === "port" && (
              <Confirm
                title={portOpen ? "Close the charge port?" : "Open the charge port?"}
                detail={portOpen == null
                  ? "The charge port state is unknown. Opening it may wake the car."
                  : portOpen
                    ? "The port door will close. This may wake the car."
                    : "The port door will open. This may wake the car."}
                confirm={portOpen ? "Close" : "Open"}
                phase={phase}
                note={note}
                onCancel={() => setSheet(null)}
                onConfirm={() => void send(portOpen ? "charge_port_close" : "charge_port_open")}
              />
            )}
            {note && sheet === "climate" && <p className={`mt-3 text-center text-sm ${phase === "failed" ? "text-rose-300" : "text-blue-200"}`}>{note}</p>}
          </div>
        </div>,
        document.body,
      )}
    </section>
  )
}

function clampC(value: number): number {
  return Math.min(C_MAX, Math.max(C_MIN, value))
}

function formatTemp(value: number): string {
  return Number.isInteger(value) ? String(value) : value.toFixed(1)
}

function Control({ label, state, active, icon, onClick }: { label: string; state: string | null; active: boolean; icon: ReactNode; onClick: () => void }) {
  return (
    <button type="button" onClick={onClick} aria-label={state == null ? `${label}, unknown` : `${label}, ${state}`} className="flex w-24 flex-col items-center gap-2">
      <span className={`flex h-[4.5rem] w-[4.5rem] items-center justify-center rounded-[1.6rem] transition active:scale-95 ${active ? "bg-blue-500 text-white shadow-[0_0_28px_rgba(59,130,246,0.55)]" : "bg-white/[0.06] text-slate-300"}`}>
        {icon}
      </span>
      <span className="text-sm font-medium text-slate-100">{label}</span>
      {state == null ? (
        <span className="text-center leading-tight">
          <span className="block text-lg font-semibold text-slate-500">—</span>
          <span className="block text-xs text-slate-500">Unknown</span>
        </span>
      ) : (
        <span className={`text-sm ${active ? "text-blue-300" : "text-slate-400"}`}>{state}</span>
      )}
    </button>
  )
}

function Confirm({ title, detail, confirm, phase, note, onCancel, onConfirm }: {
  title: string
  detail: string
  confirm: string
  phase: "ask" | "sending" | "sent" | "failed"
  note: string | null
  onCancel: () => void
  onConfirm: () => void
}) {
  return (
    <>
      <h3 id="car-confirm-title" className="text-xl font-semibold text-slate-50">{title}</h3>
      <p className="mt-1 text-sm text-slate-400">{detail}</p>
      {note && <p className={`mt-3 text-sm ${phase === "failed" ? "text-rose-300" : "text-blue-200"}`}>{note}</p>}
      <div className="mt-6 flex gap-2">
        <button type="button" className="min-h-11 flex-1 rounded-full bg-white/10 text-sm font-medium text-slate-100" onClick={onCancel}>Cancel</button>
        <button type="button" disabled={phase === "sending" || phase === "sent"} className="min-h-11 flex-1 rounded-full bg-blue-500 text-sm font-semibold text-white disabled:opacity-60" onClick={onConfirm}>
          {phase === "sending" ? "Sending…" : phase === "sent" ? "Sent" : confirm}
        </button>
      </div>
    </>
  )
}

function Round({ label, children, onClick }: { label: string; children: string; onClick: () => void }) {
  return (
    <button type="button" aria-label={label} onClick={onClick} className="flex h-12 w-12 items-center justify-center rounded-full bg-white/10 text-2xl text-slate-50 active:scale-95">
      {children}
    </button>
  )
}

function ClimateIcon() {
  return (
    <svg viewBox="0 0 24 24" className="h-7 w-7" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden>
      <path d="M12 3v10" strokeLinecap="round" />
      <path d="M8 7.5A4 4 0 1 0 12 16a4 4 0 1 0 4-8.5" strokeLinecap="round" />
    </svg>
  )
}

function SentryIcon() {
  return (
    <svg viewBox="0 0 24 24" className="h-7 w-7" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden>
      <path d="M12 3 5 6v6c0 4.5 3 7.5 7 9 4-1.5 7-4.5 7-9V6l-7-3Z" strokeLinejoin="round" />
      <circle cx="12" cy="12" r="1.6" fill="currentColor" stroke="none" />
    </svg>
  )
}

function PortIcon() {
  return (
    <svg viewBox="0 0 24 24" className="h-7 w-7" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden>
      <path d="M8 8h8v5a4 4 0 0 1-8 0V8Z" strokeLinejoin="round" />
      <path d="M10 8V5M14 8V5M12 17v3" strokeLinecap="round" />
    </svg>
  )
}
