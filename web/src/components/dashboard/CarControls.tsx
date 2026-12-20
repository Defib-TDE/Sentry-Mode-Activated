import { useEffect, useState, type ReactNode } from "react"
import { createPortal } from "react-dom"
import { useUnits } from "@/lib/units"
import {
  CONFIRM_LIMIT_MS, STATELESS_SENT_MS, chargingConfirmed, climateConfirmed, flagConfirmed, modeConfirmed, numberConfirmed, pendingLabel, portConfirmed, sentryConfirmed, tempConfirmed,
  type WatchKind,
} from "@/lib/commandConfirm"
import { ClimateSheet } from "@/components/dashboard/ClimateSheet"
import { RowSwitch } from "@/components/settings/rows/SettingsRows"
import { QUICK_CATALOG, QUICK_DEFAULT, QUICK_PREFERENCE, controlById, knownQuickIds } from "@/lib/quickControls"
import type { ClimateLive } from "@/lib/climateLive"

type Command = "climate_on" | "climate_off" | "set_temp" | "sentry_on" | "sentry_off" | "charge_port_open" | "charge_port_close"
type Sheet = "climate" | "sentry" | "port" | "windows" | "frunk" | "trunk" | "flash" | "honk" | "charging" | "media" | "wake" | "schedule" | null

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
  windowOpen,
  frunkOpen,
  trunkOpen,
  charging,
  startEditing,
  startSheet,
}: {
  hvacOn: boolean | null
  sentryMode: string | null
  portOpen: boolean | null
  setpointC: number | null
  climate?: ClimateLive | null
  shiftState?: string | null
  windowOpen?: boolean | null
  frunkOpen?: boolean | null
  trunkOpen?: boolean | null
  charging?: boolean | null
  startEditing?: boolean
  startSheet?: Sheet
}) {
  const { tempF, loaded: unitsLoaded } = useUnits()
  const sentry = sentryKind(sentryMode)
  const [sheet, setSheet] = useState<Sheet>(startSheet ?? null)
  const [phase, setPhase] = useState<"ask" | "sending" | "sent" | "failed">("ask")
  const [note, setNote] = useState<string | null>(null)
  const initial = setpointC != null && Number.isFinite(setpointC) ? clampC(setpointC) : 21
  const [cabinC, setCabinC] = useState(initial)
  const [pending, setPending] = useState<{ kind: WatchKind; expectOn: boolean; setpointC?: number; expectText?: string; seat?: string; started: number; text: string } | null>(null)
  const [layout, setLayout] = useState<string[]>(QUICK_DEFAULT)
  const [editing, setEditing] = useState(startEditing ?? false)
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

  function beginWatch(kind: WatchKind, expectOn: boolean, watchedC?: number, expectText?: string, seat?: string) {
    const started = Date.now()
    const text = pendingLabel(kind, expectOn)
    setPending({ kind, expectOn, setpointC: watchedC, expectText, seat, started, text })
    setPhase("sent")
    setNote(`${text} This confirms in a few seconds.`)
    window.dispatchEvent(new CustomEvent("sentryusb-command"))
  }

  const seatLevel = pending?.seat
    ? (pending.kind === "cool" ? climate?.cool?.[pending.seat as "fl" | "fr"] : climate?.seats?.[pending.seat as "fl" | "fr" | "rl" | "rc" | "rr"])
    : undefined
  const matched = pending != null && (pending.kind === "climate"
    ? climateConfirmed(hvacOn, pending.expectOn)
    : pending.kind === "sentry"
      ? sentryConfirmed(sentryMode, pending.expectOn)
      : pending.kind === "port"
        ? portConfirmed(portOpen, pending.expectOn)
        : pending.kind === "temp"
          ? tempConfirmed(setpointC, pending.setpointC ?? Number.NaN)
          : pending.kind === "windows"
            ? flagConfirmed(windowOpen, pending.expectOn)
            : pending.kind === "frunk"
              ? flagConfirmed(frunkOpen, true)
              : pending.kind === "trunk"
                ? flagConfirmed(trunkOpen, true)
                : pending.kind === "charge"
                  ? chargingConfirmed(charging, pending.expectOn)
                  : pending.kind === "seat" || pending.kind === "cool"
                    ? numberConfirmed(seatLevel, pending.setpointC ?? Number.NaN)
                    : pending.kind === "wheel"
                      ? flagConfirmed(climate?.wheel, pending.expectOn)
                      : pending.kind === "defrost"
                        ? flagConfirmed(climate?.max_defrost ?? climate?.front_defrost, pending.expectOn)
                        : pending.kind === "keeper"
                          ? modeConfirmed(climate?.keeper, pending.expectText ?? "")
                          : pending.kind === "overheat"
                            ? modeConfirmed(climate?.overheat, pending.expectText ?? "")
                            : pending.kind === "auto"
                              ? flagConfirmed(pending.seat === "fr" ? climate?.auto_seat?.fr : climate?.auto_seat?.fl, pending.expectOn)
                              : pending.kind === "volume"
                                ? false
                                : false)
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
      setNote("Not confirmed. The car did not show that change. You can try again.")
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
        setNote("Sent.")
        window.dispatchEvent(new CustomEvent("sentryusb-command"))
        window.setTimeout(() => {
          setPhase((current) => current === "sent" ? "ask" : current)
          setNote((current) => current === "Sent." ? null : current)
        }, STATELESS_SENT_MS)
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
      <div className="mb-3 flex items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-slate-200">Controls</h2>
        <div className="flex items-center gap-2">
          {editing && (
            <button type="button" className="min-h-11 rounded-full px-3 text-sm font-medium text-slate-200" onClick={() => void saveLayout([...QUICK_DEFAULT])}>Reset</button>
          )}
          <button type="button" aria-label={editing ? "Done editing controls" : "Edit controls"} aria-pressed={editing} className="flex h-11 items-center justify-center rounded-full bg-white/10 px-3 text-sm font-semibold text-slate-100" style={editing ? { background: "var(--color-accent)", color: "#fff" } : undefined} onClick={() => setEditing((value) => !value)}>
            {editing ? "Done" : <GearIcon />}
          </button>
        </div>
      </div>
      {editing && <p className="mb-2 text-xs text-slate-500">Shown on the row. The list below changes it immediately.</p>}
      <div className="grid grid-cols-3 gap-2 sm:grid-cols-6">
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
          {QUICK_CATALOG.map((item) => {
            const on = layout.includes(item.id)
            const index = layout.indexOf(item.id)
            return (
              <div key={item.id} draggable={on} onDragStart={() => setDragId(item.id)} onDragOver={(event) => event.preventDefault()} onDrop={() => {
                if (!dragId || dragId === item.id) return
                const next = layout.filter((id) => id !== dragId)
                const at = next.indexOf(item.id)
                next.splice(at < 0 ? next.length : at, 0, dragId)
                setDragId(null)
                void saveLayout(next)
              }} className="flex min-h-11 items-center gap-1 rounded-xl border border-white/10 bg-white/[0.04] px-1">
                <button type="button" className="icon-hit flex h-11 w-11 shrink-0 items-center justify-center" aria-label={`Drag ${item.label}`}><GripIcon /></button>
                <span className="min-w-0 flex-1 truncate text-sm font-medium text-slate-100">{item.label}</span>
                <button type="button" className="icon-hit flex h-11 w-11 items-center justify-center disabled:opacity-35" aria-label={`Move ${item.label} up`} disabled={!on || index === 0} onClick={() => { if (index > 0) { const next = [...layout]; [next[index - 1], next[index]] = [next[index], next[index - 1]]; void saveLayout(next) } }}><Chevron direction="up" /></button>
                <button type="button" className="icon-hit flex h-11 w-11 items-center justify-center disabled:opacity-35" aria-label={`Move ${item.label} down`} disabled={!on || index === layout.length - 1} onClick={() => { if (index >= 0 && index < layout.length - 1) { const next = [...layout]; [next[index + 1], next[index]] = [next[index], next[index + 1]]; void saveLayout(next) } }}><Chevron direction="down" /></button>
                <span className="flex h-11 w-11 items-center justify-center"><RowSwitch label={`Show ${item.label}`} checked={on} onChange={(next) => void saveLayout(next ? [...layout, item.id] : layout.filter((id) => id !== item.id))} /></span>
              </div>
            )
          })}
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
                  onSeat={(seat, level) => void sendNamed("seat_heat", level, seat, () => beginWatch("seat", true, level, undefined, seat))}
                  onCool={(seat, level) => void sendNamed("seat_cool", level, seat, () => beginWatch("cool", true, level, undefined, seat))}
                  onWheel={(on) => void sendNamed("wheel_heat", on ? 1 : 0, undefined, () => beginWatch("wheel", on))}
                  onDefrost={(on) => void sendNamed("defrost_max", on ? 1 : 0, undefined, () => beginWatch("defrost", on))}
                  onKeeper={(mode) => void sendNamed("climate_keeper", undefined, mode, () => beginWatch("keeper", true, undefined, mode))}
                  onOverheat={(mode) => void sendNamed("cabin_overheat", undefined, mode, () => beginWatch("overheat", true, undefined, mode))}
                  onAutoSeat={(seat, on) => void sendNamed("auto_seat", on ? 1 : 0, seat, () => beginWatch("auto", on, undefined, undefined, seat))}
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
            {sheet === "windows" && <ParkConfirm parked={parked} title="Vent the windows?" detail="The windows vent, or close if you choose close. The car must be in Park." confirm="Vent" phase={phase} note={note} onCancel={() => setSheet(null)} onConfirm={() => void sendNamed("windows_vent", undefined, undefined, () => beginWatch("windows", true))} extra={<button type="button" disabled={!parked || phase === "sending"} className="mt-2 min-h-11 w-full rounded-full bg-white/10 text-sm text-slate-100 disabled:opacity-40" onClick={() => void sendNamed("windows_close", undefined, undefined, () => beginWatch("windows", false))}>Close windows</button>} />}
            {sheet === "frunk" && <ParkConfirm parked={parked} title="Open the frunk?" detail="The front trunk will open. The car must be in Park." confirm="Open frunk" phase={phase} note={note} onCancel={() => setSheet(null)} onConfirm={() => void sendNamed("frunk_open", undefined, undefined, () => beginWatch("frunk", true))} />}
            {sheet === "trunk" && <ParkConfirm parked={parked} title="Open the trunk?" detail="The rear trunk will open. The car must be in Park." confirm="Open trunk" phase={phase} note={note} onCancel={() => setSheet(null)} onConfirm={() => void sendNamed("trunk_open", undefined, undefined, () => beginWatch("trunk", true))} />}
            {sheet === "flash" && <Confirm title="Flash the lights?" detail="The lights flash so you can find the car. This may wake it." confirm="Flash" phase={phase} note={note} onCancel={() => setSheet(null)} onConfirm={() => void sendNamed("flash_lights")} />}
            {sheet === "honk" && <Confirm title="Honk the horn?" detail="The horn sounds. This may wake the car." confirm="Honk" phase={phase} note={note} onCancel={() => setSheet(null)} onConfirm={() => void sendNamed("honk")} />}
            {sheet === "wake" && <Confirm title="Wake the car?" detail="This asks the car to wake. It does not start driving." confirm="Wake" phase={phase} note={note} onCancel={() => setSheet(null)} onConfirm={() => void sendNamed("wake")} />}
            {sheet === "charging" && (
              <div>
                <h3 id="car-confirm-title" className="text-xl font-semibold text-slate-50">Charging</h3>
                <p className="mt-1 text-sm text-slate-400">Start or stop charging. The charge port is its own control.</p>
                <div className="mt-4 flex gap-2">
                  <button type="button" className="min-h-11 flex-1 rounded-full text-sm font-semibold text-white" style={{ background: "var(--color-accent)" }} onClick={() => void sendNamed("charge_start", undefined, undefined, () => beginWatch("charge", true))}>Start</button>
                  <button type="button" className="min-h-11 flex-1 rounded-full bg-white/10 text-sm text-slate-100" onClick={() => void sendNamed("charge_stop", undefined, undefined, () => beginWatch("charge", false))}>Stop</button>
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
                <div className="mt-2 flex gap-2">
                  <button type="button" className="min-h-11 flex-1 rounded-full bg-white/10 text-sm text-slate-100" onClick={() => void sendNamed("media_volume_down", undefined, undefined, () => beginWatch("volume", false))}>Quieter</button>
                  <button type="button" className="min-h-11 flex-1 rounded-full bg-white/10 text-sm text-slate-100" onClick={() => void sendNamed("media_volume_up", undefined, undefined, () => beginWatch("volume", true))}>Louder</button>
                </div>
                {note && <p className="mt-3 text-sm text-slate-300">{note}</p>}
              </div>
            )}
            {sheet === "schedule" && (
              <ScheduleSheet phase={phase} note={note} onSend={(command, on, minutes) => void sendNamed(command, on ? 1 : 0, minutes, () => beginWatch("schedule", on))} />
            )}
          </div>
        </div>,
        document.body,
      )}
    </section>
  )
}

function minutesOf(value: string): string {
  const [hour, minute] = value.split(":")
  return String(Number(hour) * 60 + Number(minute))
}

function ScheduleSheet({ phase, note, onSend }: { phase: string; note: string | null; onSend: (command: string, on: boolean, minutes: string) => void }) {
  const [chargeAt, setChargeAt] = useState("22:00")
  const [departAt, setDepartAt] = useState("07:30")
  const busy = phase === "sending"
  return (
    <div>
      <h3 id="car-confirm-title" className="text-xl font-semibold text-slate-50">Schedules</h3>
      <p className="mt-1 text-sm text-slate-400">Scheduled charging and a departure time that preconditions the cabin. This does not start, lock, or unlock the car.</p>
      <label className="mt-4 block text-sm text-slate-300">Charge starts
        <input aria-label="Scheduled charge time" type="time" value={chargeAt} onChange={(event) => setChargeAt(event.target.value)} className="mt-1 min-h-11 w-full rounded-xl bg-white/10 px-3 text-slate-100" />
      </label>
      <div className="mt-2 flex gap-2">
        <button type="button" disabled={busy} className="min-h-11 flex-1 rounded-full text-sm font-semibold text-white disabled:opacity-40" style={{ background: "var(--color-accent)" }} onClick={() => onSend("scheduled_charge", true, minutesOf(chargeAt))}>Turn charge schedule on</button>
        <button type="button" disabled={busy} className="min-h-11 flex-1 rounded-full bg-white/10 text-sm text-slate-100 disabled:opacity-40" onClick={() => onSend("scheduled_charge", false, "0")}>Off</button>
      </div>
      <label className="mt-4 block text-sm text-slate-300">Depart at
        <input aria-label="Scheduled departure time" type="time" value={departAt} onChange={(event) => setDepartAt(event.target.value)} className="mt-1 min-h-11 w-full rounded-xl bg-white/10 px-3 text-slate-100" />
      </label>
      <div className="mt-2 flex gap-2">
        <button type="button" disabled={busy} className="min-h-11 flex-1 rounded-full text-sm font-semibold text-white disabled:opacity-40" style={{ background: "var(--color-accent)" }} onClick={() => onSend("scheduled_departure", true, minutesOf(departAt))}>Turn departure on</button>
        <button type="button" disabled={busy} className="min-h-11 flex-1 rounded-full bg-white/10 text-sm text-slate-100 disabled:opacity-40" onClick={() => onSend("scheduled_departure", false, "0")}>Off</button>
      </div>
      {note && <p className="mt-3 text-sm text-slate-300">{note}</p>}
    </div>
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
    <button type="button" onClick={onClick} aria-label={state == null ? `${label}, unknown` : `${label}, ${state}`} className="flex w-full flex-col items-center gap-2">
      <span className={`flex h-[4.5rem] w-[4.5rem] items-center justify-center rounded-[1.6rem] transition active:scale-95 ${active ? "bg-blue-500 text-white shadow-[0_0_28px_rgba(59,130,246,0.55)]" : "control-well"}`}>
        {icon}
      </span>
      <span className="text-sm font-medium text-slate-100">{label}</span>
      {state == null ? (
        <span className="h-5 text-sm text-slate-500" aria-label="unknown">—</span>
      ) : (
        <span className={`h-5 whitespace-nowrap ${state.includes("…") ? "text-xs" : "text-sm"} ${active ? "control-state-on" : "text-slate-400"}`}>{state}</span>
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
  const common = { fill: "none", stroke: "currentColor", strokeWidth: 1.8, strokeLinecap: "round" as const, strokeLinejoin: "round" as const }
  return (
    <svg viewBox="0 0 24 24" className="h-7 w-7" aria-hidden>
      {id === "sentry" && <path {...common} d="M12 3 5 6v6c0 4.5 3 7.5 7 9 4-1.5 7-4.5 7-9V6l-7-3Z" />}
      {(id === "charge_port" || id === "charging") && <><path {...common} d="M9 7h6v4a3 3 0 0 1-6 0V7Z" /><path {...common} d="M10 7V4M14 7V4M12 14v3" /></>}
      {id === "windows" && <><rect {...common} x="4" y="6" width="16" height="12" rx="2" /><path {...common} d="M4 12h16M12 6v6" /></>}
      {(id === "frunk" || id === "trunk") && <><path {...common} d="M4 16h16v3H4z" /><path {...common} d="M6 16 8 9h8l2 7" /></>}
      {id === "flash" && <path {...common} d="M13 2 4 14h7l-1 8 9-12h-7l1-8Z" />}
      {id === "honk" && <path {...common} d="M4 10v4h4l5 4V6L8 10H4Z" />}
      {id === "media" && <path {...common} d="M8 6v12l10-6L8 6Z" />}
      {id === "wake" && <><circle {...common} cx="12" cy="12" r="4" /><path {...common} d="M12 3v2M12 19v2M3 12h2M19 12h2" /></>}
      {id === "climate" && <><path {...common} d="M12 3v8" /><path {...common} d="M8 8a4 4 0 1 0 4 7 4 4 0 1 0 4-7" /></>}
      {id === "schedule" && <><circle {...common} cx="12" cy="12" r="8" /><path {...common} d="M12 8v4l3 2" /></>}
    </svg>
  )
}

function GripIcon() {
  return (
    <svg viewBox="0 0 24 24" className="h-5 w-5" fill="currentColor" aria-hidden>
      {[6, 12, 18].flatMap((y) => [8, 16].map((x) => <circle key={`${x}-${y}`} cx={x} cy={y} r="1.7" />))}
    </svg>
  )
}

function Chevron({ direction }: { direction: "up" | "down" }) {
  return (
    <svg viewBox="0 0 24 24" className="h-6 w-6" fill="none" stroke="currentColor" strokeWidth="2.4" aria-hidden>
      <path d={direction === "up" ? "M6 14l6-6 6 6" : "M6 10l6 6 6-6"} strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  )
}

