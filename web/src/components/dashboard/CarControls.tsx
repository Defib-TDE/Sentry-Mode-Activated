import { useEffect, useState, type ReactNode } from "react"
import { createPortal } from "react-dom"
import { useUnits } from "@/lib/units"
import {
  CONFIRM_LIMIT_MS, climateConfirmed, pendingLabel, portConfirmed, sentryConfirmed, tempConfirmed,
  type WatchKind,
} from "@/lib/commandConfirm"
import { ClimateSheet } from "@/components/dashboard/ClimateSheet"
import { QUICK_CATALOG, QUICK_DEFAULT, QUICK_PREFERENCE, controlById, knownQuickIds } from "@/lib/quickControls"
import type { ClimateLive } from "@/lib/climateLive"

type Command = "climate_on" | "climate_off" | "set_temp" | "sentry_on" | "sentry_off" | "charge_port_open" | "charge_port_close"
type Sheet = "climate" | "sentry" | "port" | "windows" | "frunk" | "trunk" | "flash" | "honk" | "charging" | "media" | "wake" | null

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
  climate,
  shiftState,
}: {
  hvacOn: boolean | null
  sentryMode: string | null
  portOpen: boolean | null
  setpointC: number | null
  climate?: ClimateLive | null
  shiftState?: string | null
}) {
  const { tempF, loaded: unitsLoaded } = useUnits()
  const sentry = sentryKind(sentryMode)
  const [sheet, setSheet] = useState<Sheet>(null)
  const [phase, setPhase] = useState<"ask" | "sending" | "sent" | "failed">("ask")
  const [note, setNote] = useState<string | null>(null)
  const initial = setpointC != null && Number.isFinite(setpointC) ? clampC(setpointC) : 21
  const [cabinC, setCabinC] = useState(initial)
  const [pending, setPending] = useState<{ kind: WatchKind; expectOn: boolean; setpointC?: number; started: number; text: string } | null>(null)
  const [layout, setLayout] = useState<string[]>(QUICK_DEFAULT)
  const [editing, setEditing] = useState(false)
  const [dragId, setDragId] = useState<string | null>(null)
  const parked = shiftState === "Park" || shiftState === "P"

  useEffect(() => {
    let stop = false
    fetch(`/api/config/preference?key=${QUICK_PREFERENCE}`)
      .then((response) => response.ok ? response.json() : null)
      .then((body) => { if (!stop && body?.is_set) setLayout(knownQuickIds(body.value)) })
      .catch(() => {})
    return () => { stop = true }
  }, [])

  async function saveLayout(next: string[]) {
    setLayout(next)
    await fetch("/api/config/preference", {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ key: QUICK_PREFERENCE, value: next }),
    }).catch(() => {})
  }

  function beginWatch(kind: WatchKind, expectOn: boolean, watchedC?: number) {
    const started = Date.now()
    const text = pendingLabel(kind, expectOn)
    setPending({ kind, expectOn, setpointC: watchedC, started, text })
    setPhase("sent")
    setNote(`${text} This confirms in a few seconds.`)
    window.dispatchEvent(new CustomEvent("sentryusb-command"))
  }

  const matched = pending != null && (pending.kind === "climate"
    ? climateConfirmed(hvacOn, pending.expectOn)
    : pending.kind === "sentry"
      ? sentryConfirmed(sentryMode, pending.expectOn)
      : pending.kind === "port"
        ? portConfirmed(portOpen, pending.expectOn)
        : tempConfirmed(setpointC, pending.setpointC ?? Number.NaN))
  if (pending && matched) {
    setPending(null)
    setPhase("ask")
    setNote(null)
  }
  useEffect(() => {
    if (!pending || matched) return
    const left = CONFIRM_LIMIT_MS - (Date.now() - pending.started)
    const timer = window.setTimeout(() => {
      setPending(null)
      setPhase("failed")
      setNote("The car has not confirmed that yet.")
    }, Math.max(0, left))
    return () => window.clearTimeout(timer)
  }, [pending, matched])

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

  async function sendNamed(command: string, value?: number, target?: string, watch?: () => void) {
    setPhase("sending")
    setNote(null)
    try {
      const res = await fetch("/api/car/command", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ command, confirm: true, value, target }),
      })
      const body = await res.json().catch(() => ({}))
      if (!res.ok) throw new Error(typeof body.error === "string" ? body.error : "The car did not accept that.")
      if (watch) watch()
      else {
        setPhase("sent")
        setNote("Sent. This confirms in a few seconds.")
        window.dispatchEvent(new CustomEvent("sentryusb-command"))
      }
    } catch (error) {
      setPhase("failed")
      setNote(error instanceof Error ? error.message : "Could not send that.")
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
      if (command === "climate_off") beginWatch("climate", false)
      else if (command === "set_temp") beginWatch("temp", true, cabinC)
      else if (command === "sentry_on" || command === "sentry_off") beginWatch("sentry", command === "sentry_on")
      else if (command === "charge_port_open" || command === "charge_port_close") beginWatch("port", command === "charge_port_open")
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
      beginWatch("climate", true)
    } catch (error) {
      setPhase("failed")
      setNote(error instanceof Error ? error.message : "Could not send that.")
    }
  }

  return (
    <section aria-label="Car controls" className="glass-card px-4 py-5 sm:px-6">
      <div className="mb-3 flex items-center justify-between">
        <h2 className="text-sm font-semibold text-slate-200">Controls</h2>
        <button type="button" aria-label={editing ? "Done editing controls" : "Edit controls"} aria-pressed={editing} className="flex h-11 w-11 items-center justify-center rounded-full bg-white/10 text-slate-200" onClick={() => setEditing((value) => !value)}>
          <GearIcon />
        </button>
      </div>
      <div className="flex flex-wrap items-start justify-around gap-2">
        {layout.map((id) => {
          const item = controlById(id)
          if (!item) return null
          const state = stateFor(id, { pending, hvacOn, sentry, portOpen })
          return (
            <Control key={id} label={item.label} state={state} active={state === "On" || state === "Open"} icon={iconFor(item.id)} onClick={() => open(item.sheet ?? null)} />
          )
        })}
      </div>
      {editing && (
        <div className="mt-4 space-y-2 border-t border-white/10 pt-3">
          <p className="text-xs text-slate-400">Choose what stays on the row, and drag to reorder.</p>
          {QUICK_CATALOG.map((item) => {
            const on = layout.includes(item.id)
            return (
              <div key={item.id} draggable={on} onDragStart={() => setDragId(item.id)} onDragOver={(event) => event.preventDefault()} onDrop={() => {
                if (!dragId || dragId === item.id) return
                const next = layout.filter((id) => id !== dragId)
                const at = next.indexOf(item.id)
                next.splice(at < 0 ? next.length : at, 0, dragId)
                setDragId(null)
                void saveLayout(next)
              }} className="flex min-h-11 items-center gap-2 rounded-xl bg-white/[0.04] px-2">
                <span className="w-6 text-center text-slate-500" aria-hidden>⋮⋮</span>
                <span className="flex-1 text-sm text-slate-100">{item.label}</span>
                <button type="button" className="min-h-11 min-w-11 text-xs text-slate-300" aria-label={`Move ${item.label} up`} onClick={() => { const i = layout.indexOf(item.id); if (i > 0) { const next = [...layout]; [next[i - 1], next[i]] = [next[i], next[i - 1]]; void saveLayout(next) } }}>Up</button>
                <button type="button" className="min-h-11 min-w-11 text-xs text-slate-300" aria-label={`Move ${item.label} down`} onClick={() => { const i = layout.indexOf(item.id); if (i >= 0 && i < layout.length - 1) { const next = [...layout]; [next[i + 1], next[i]] = [next[i], next[i + 1]]; void saveLayout(next) } }}>Down</button>
                <button type="button" aria-pressed={on} className="min-h-11 rounded-full px-3 text-xs font-medium text-white" style={{ background: on ? "var(--color-accent)" : "rgba(255,255,255,0.12)" }} onClick={() => void saveLayout(on ? layout.filter((id) => id !== item.id) : [...layout, item.id])}>{on ? "On" : "Off"}</button>
              </div>
            )
          })}
          <button type="button" className="min-h-11 text-sm text-slate-300" onClick={() => void saveLayout([...QUICK_DEFAULT])}>Reset to default</button>
        </div>
      )}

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
            className={`glass-card w-full rounded-t-3xl px-5 pb-5 pt-4 sm:rounded-3xl sm:p-6 ${sheet === "climate" ? "sm:max-w-lg" : "sm:max-w-md"}`}
            onClick={(event) => event.stopPropagation()}
          >
            <div className="mx-auto mb-4 h-1 w-10 rounded-full bg-white/20 sm:hidden" />
            {sheet === "climate" && (
              <>
                <h3 id="car-confirm-title" className="mb-3 text-xl font-semibold text-slate-50">Climate</h3>
                <ClimateSheet
                  live={climate ?? null}
                  shown={shown}
                  unit={unit}
                  unitsLoaded={unitsLoaded}
                  tempF={tempF}
                  cabinC={cabinC}
                  hvacOn={hvacOn}
                  phase={phase}
                  note={note}
                  onStep={step}
                  onCabin={(celsius) => setCabinC(clampC(celsius))}
                  onTurnOn={() => void turnClimateOn()}
                  onTurnOff={() => void send("climate_off")}
                  onSeat={(seat, level) => void sendNamed("seat_heat", level, seat)}
                  onCool={(seat, level) => void sendNamed("seat_cool", level, seat)}
                  onWheel={(on) => void sendNamed("wheel_heat", on ? 1 : 0)}
                  onDefrost={(on) => void sendNamed("defrost_max", on ? 1 : 0)}
                  onKeeper={(mode) => void sendNamed("climate_keeper", undefined, mode)}
                  onOverheat={(mode) => void sendNamed("cabin_overheat", undefined, mode)}
                />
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
            {sheet === "windows" && <ParkConfirm parked={parked} title="Vent the windows?" detail="The windows vent, or close if you choose close. The car must be in Park." confirm="Vent" phase={phase} note={note} onCancel={() => setSheet(null)} onConfirm={() => void sendNamed("windows_vent")} extra={<button type="button" disabled={!parked || phase === "sending"} className="mt-2 min-h-11 w-full rounded-full bg-white/10 text-sm text-slate-100 disabled:opacity-40" onClick={() => void sendNamed("windows_close")}>Close windows</button>} />}
            {sheet === "frunk" && <ParkConfirm parked={parked} title="Open the frunk?" detail="The front trunk will open. The car must be in Park." confirm="Open frunk" phase={phase} note={note} onCancel={() => setSheet(null)} onConfirm={() => void sendNamed("frunk_open")} />}
            {sheet === "trunk" && <ParkConfirm parked={parked} title="Open the trunk?" detail="The rear trunk will open. The car must be in Park." confirm="Open trunk" phase={phase} note={note} onCancel={() => setSheet(null)} onConfirm={() => void sendNamed("trunk_open")} />}
            {sheet === "flash" && <Confirm title="Flash the lights?" detail="The lights flash so you can find the car. This may wake it." confirm="Flash" phase={phase} note={note} onCancel={() => setSheet(null)} onConfirm={() => void sendNamed("flash_lights")} />}
            {sheet === "honk" && <Confirm title="Honk the horn?" detail="The horn sounds. This may wake the car." confirm="Honk" phase={phase} note={note} onCancel={() => setSheet(null)} onConfirm={() => void sendNamed("honk")} />}
            {sheet === "wake" && <Confirm title="Wake the car?" detail="This asks the car to wake. It does not start driving." confirm="Wake" phase={phase} note={note} onCancel={() => setSheet(null)} onConfirm={() => void sendNamed("wake")} />}
            {sheet === "charging" && (
              <div>
                <h3 id="car-confirm-title" className="text-xl font-semibold text-slate-50">Charging</h3>
                <p className="mt-1 text-sm text-slate-400">Start or stop charging. The charge port is its own control.</p>
                <div className="mt-4 flex gap-2">
                  <button type="button" className="min-h-11 flex-1 rounded-full text-sm font-semibold text-white" style={{ background: "var(--color-accent)" }} onClick={() => void sendNamed("charge_start")}>Start</button>
                  <button type="button" className="min-h-11 flex-1 rounded-full bg-white/10 text-sm text-slate-100" onClick={() => void sendNamed("charge_stop")}>Stop</button>
                </div>
                {note && <p className="mt-3 text-sm text-slate-300">{note}</p>}
              </div>
            )}
            {sheet === "media" && (
              <div>
                <h3 id="car-confirm-title" className="text-xl font-semibold text-slate-50">Media</h3>
                <div className="mt-4 flex gap-2">
                  <button type="button" className="min-h-11 flex-1 rounded-full bg-white/10 text-sm text-slate-100" onClick={() => void sendNamed("media_prev")}>Previous</button>
                  <button type="button" className="min-h-11 flex-1 rounded-full text-sm font-semibold text-white" style={{ background: "var(--color-accent)" }} onClick={() => void sendNamed("media_play")}>Play or pause</button>
                  <button type="button" className="min-h-11 flex-1 rounded-full bg-white/10 text-sm text-slate-100" onClick={() => void sendNamed("media_next")}>Next</button>
                </div>
                {note && <p className="mt-3 text-sm text-slate-300">{note}</p>}
              </div>
            )}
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

function stateFor(id: string, ctx: { pending: { kind: WatchKind; text: string; expectOn: boolean } | null; hvacOn: boolean | null; sentry: "on" | "off" | null; portOpen: boolean | null }): string | null {
  if (id === "climate") return ctx.pending?.kind === "climate" || ctx.pending?.kind === "temp" ? ctx.pending.text : ctx.hvacOn == null ? null : ctx.hvacOn ? "On" : "Off"
  if (id === "sentry") return ctx.pending?.kind === "sentry" ? ctx.pending.text : ctx.sentry == null ? null : ctx.sentry === "on" ? "On" : "Off"
  if (id === "charge_port") return ctx.pending?.kind === "port" ? ctx.pending.text : ctx.portOpen == null ? null : ctx.portOpen ? "Open" : "Closed"
  return null
}

function ParkConfirm({ parked, extra, onConfirm, ...props }: { parked: boolean; extra?: ReactNode } & Parameters<typeof Confirm>[0]) {
  return (
    <>
      <Confirm {...props} onConfirm={() => { if (parked) onConfirm() }} detail={parked ? props.detail : "Park the car first. Windows and the trunks stay closed while it is not in Park."} />
      {parked ? extra : null}
    </>
  )
}

function GearIcon() {
  return (
    <svg viewBox="0 0 24 24" className="h-5 w-5" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden>
      <circle cx="12" cy="12" r="3" />
      <path d="M12 3v2.2M12 18.8V21M3 12h2.2M18.8 12H21M5.6 5.6l1.6 1.6M16.8 16.8l1.6 1.6M18.4 5.6l-1.6 1.6M7.2 16.8l-1.6 1.6" strokeLinecap="round" />
    </svg>
  )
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
        <span className={`whitespace-nowrap ${state.includes("…") ? "text-xs" : "text-sm"} ${active ? "text-blue-300" : "text-slate-400"}`}>{state}</span>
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

function iconFor(id: string) {
  const path = id === "sentry" ? "M12 3 5 6v6c0 4.5 3 7.5 7 9 4-1.5 7-4.5 7-9V6l-7-3Z"
    : id === "charge_port" || id === "charging" ? "M8 8h8v5a4 4 0 0 1-8 0V8ZM12 17v3"
    : id === "windows" ? "M4 10h16M4 14h16M8 6v12M16 6v12"
    : id === "frunk" || id === "trunk" ? "M4 14h16v4H4zM6 14V9h12v5"
    : id === "flash" ? "M13 2 4 14h7l-1 8 9-12h-7l1-8Z"
    : id === "honk" ? "M4 10v4h4l5 4V6L8 10H4Z"
    : id === "media" ? "M8 6v12l10-6L8 6Z"
    : id === "wake" ? "M12 3v4M12 17v4M4.9 4.9l2.8 2.8M16.3 16.3l2.8 2.8"
    : "M12 3v10M8 7.5A4 4 0 1 0 12 16a4 4 0 1 0 4-8.5"
  return (
    <svg viewBox="0 0 24 24" className="h-7 w-7" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden>
      <path d={path} strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  )
}

