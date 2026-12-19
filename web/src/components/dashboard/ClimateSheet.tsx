import type { ReactNode } from "react"
import { ClimateFavorites } from "@/components/dashboard/ClimateFavorites"
import { SEAT_LABEL, type ClimateLive, type SeatId } from "@/lib/climateLive"

const SEATS: SeatId[] = ["fl", "fr", "rl", "rc", "rr"]

export function ClimateSheet({
  live, shown, unit, unitsLoaded, tempF, cabinC, hvacOn, phase, note, onStep, onCabin, onTurnOn, onTurnOff, onSeat, onCool, onWheel, onDefrost, onKeeper, onOverheat, onAutoSeat,
}: {
  live: ClimateLive | null
  shown: number | null
  unit: string
  unitsLoaded: boolean
  tempF: boolean
  cabinC: number
  hvacOn: boolean | null
  phase: "ask" | "sending" | "sent" | "failed"
  note: string | null
  onStep: (dir: -1 | 1) => void
  onCabin: (c: number) => void
  onTurnOn: () => void
  onTurnOff: () => void
  onSeat: (seat: SeatId, level: number) => void
  onCool: (seat: "fl" | "fr", level: number) => void
  onWheel: (on: boolean) => void
  onDefrost: (on: boolean) => void
  onKeeper: (mode: string) => void
  onOverheat: (mode: string) => void
  onAutoSeat?: (seat: "fl" | "fr", on: boolean) => void
}) {
  const seats = live?.seats ?? {}
  const cool = live?.cool ?? {}
  const visibleSeats = SEATS.filter((id) => seats[id] != null || (id === "fl" || id === "fr") && cool[id] != null)
  return (
    <div className="space-y-2">
      <Card title="Cabin">
        <div className="flex items-center justify-center gap-3">
          <Step onClick={() => onStep(-1)} label="Lower temperature" disabled={!unitsLoaded || phase === "sending"} />
          <div className="min-w-24 text-center">
            <p className="text-4xl font-semibold tabular-nums text-slate-50">{shown ?? "–"}<span className="text-lg text-slate-400">{unit}</span></p>
            <p className="text-xs text-slate-500">{hvacOn ? "Climate is on" : hvacOn == null ? "Waiting for the car" : "Climate is off"}{live?.auto ? " · Auto" : ""}{live?.fan != null ? ` · Fan ${live.fan}` : ""}</p>
          </div>
          <Step onClick={() => onStep(1)} label="Raise temperature" disabled={!unitsLoaded || phase === "sending"} />
        </div>
        <ClimateFavorites tempF={tempF} unitsLoaded={unitsLoaded} cabinC={cabinC} onPick={onCabin} />
        <div className="mt-3 flex gap-2">
          <button type="button" className="min-h-11 flex-1 rounded-full text-sm font-semibold text-white disabled:opacity-60" style={{ background: "var(--color-accent)" }} disabled={phase === "sending"} onClick={onTurnOn}>Turn on</button>
          <button type="button" className="min-h-11 flex-1 rounded-full bg-white/10 text-sm font-semibold text-slate-100 disabled:opacity-60" disabled={phase === "sending"} onClick={onTurnOff}>Turn off</button>
        </div>
      </Card>

      {visibleSeats.length > 0 && (
        <Card title="Seats">
          <div className="space-y-2">
            <div className="grid grid-cols-2 gap-2">
              {(["fl", "fr"] as const).filter((id) => visibleSeats.includes(id)).map((id) => (
                <Seat key={id} id={id} heat={seats[id]} cool={cool[id]} onHeat={() => onSeat(id, nextLevel(seats[id]))} onCool={() => onCool(id, nextLevel(cool[id]))} />
              ))}
            </div>
            {visibleSeats.some((id) => id === "rl" || id === "rc" || id === "rr") && (
              <div className="grid grid-cols-3 gap-2">
                {(["rl", "rc", "rr"] as const).filter((id) => visibleSeats.includes(id)).map((id) => (
                  <Seat key={id} id={id} heat={seats[id]} onHeat={() => onSeat(id, nextLevel(seats[id]))} />
                ))}
              </div>
            )}
          </div>
          <p className="mt-2 text-center text-xs text-slate-500">Tap a seat to step the heat. Front seats can cool.</p>
          {onAutoSeat && (live?.auto_seat?.fl != null || live?.auto_seat?.fr != null) && (
            <div className="mt-2 flex flex-wrap gap-2">
              {live?.auto_seat?.fl != null && <Toggle label="Auto driver seat" on={live.auto_seat.fl} onClick={() => onAutoSeat("fl", !live.auto_seat?.fl)} />}
              {live?.auto_seat?.fr != null && <Toggle label="Auto passenger seat" on={live.auto_seat.fr} onClick={() => onAutoSeat("fr", !live.auto_seat?.fr)} />}
            </div>
          )}
        </Card>
      )}

      {(live?.wheel != null || live?.front_defrost != null || live?.max_defrost != null || live?.rear_defrost != null) && (
        <Card title="Wheel and defrost">
          <div className="flex flex-wrap gap-2">
            {live?.wheel != null && <Toggle label="Steering wheel" on={live.wheel} onClick={() => onWheel(!live.wheel)} />}
            {(live?.front_defrost != null || live?.max_defrost != null) && (
              <Toggle label="Max defrost" on={live?.max_defrost === true || live?.front_defrost === true} onClick={() => onDefrost(!(live?.max_defrost === true))} />
            )}
          </div>
          {live?.rear_defrost != null && (
            <p className="mt-2 text-xs text-slate-500">Rear defrost is {live.rear_defrost ? "on" : "off"}. This connection can show it, and the car changes it from the screen.</p>
          )}
        </Card>
      )}

      {(live?.keeper != null || live?.overheat != null) && (
        <Card title="Modes">
          {live?.keeper != null && (
            <Segment label="Keep climate" value={live.keeper} options={[["off", "Off"], ["on", "On"], ["dog", "Dog"], ["camp", "Camp"]]} onPick={onKeeper} />
          )}
          {live?.overheat != null && (
            <Segment label="Cabin overheat protection" value={live.overheat} options={[["off", "Off"], ["on", "On"], ["fan", "Fan"]]} onPick={onOverheat} />
          )}
          <p className="mt-2 text-[11px] text-slate-500">Dog, Camp, and overheat protection stay on after you leave the car.</p>
        </Card>
      )}
      {note && <p className="text-sm text-slate-300">{note}</p>}
    </div>
  )
}

function nextLevel(current: number | undefined): number {
  const level = current ?? 0
  return level >= 3 ? 0 : level + 1
}

function Card({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="climate-card rounded-2xl border p-2.5">
      <h3 className="mb-2 text-xs font-semibold uppercase tracking-wide text-slate-500">{title}</h3>
      {children}
    </section>
  )
}

function Step({ onClick, label, disabled }: { onClick: () => void; label: string; disabled: boolean }) {
  return <button type="button" aria-label={label} disabled={disabled} onClick={onClick} className="flex h-11 w-11 items-center justify-center rounded-full bg-white/10 text-xl text-slate-100 disabled:opacity-40">{label.startsWith("Lower") ? "–" : "+"}</button>
}

function Seat({ id, heat, cool, onHeat, onCool }: { id: SeatId; heat?: number; cool?: number; onHeat: () => void; onCool?: () => void }) {
  const heatLevel = heat ?? 0
  return (
    <div className="seat-tile flex h-full flex-col rounded-2xl border px-1.5 py-2">
      <button type="button" onClick={onHeat} className="flex min-h-11 flex-1 flex-col items-center justify-center gap-1" aria-label={`${SEAT_LABEL[id]} heat ${heatLevel} of 3`}>
        <span className="text-center text-xs font-semibold leading-tight text-slate-100">{SEAT_LABEL[id]}</span>
        <span className="text-lg font-semibold tabular-nums leading-none text-slate-50">{heatLevel}</span>
        <Bars level={heatLevel} cool={false} />
      </button>
      {cool != null && onCool && (
        <button type="button" onClick={onCool} className="seat-cool mt-1 flex min-h-11 flex-col items-center justify-center gap-1 border-t pt-1 text-[11px] font-semibold" aria-label={`${SEAT_LABEL[id]} cool ${cool} of 3`}>
          Cool {cool}
          <Bars level={cool} cool />
        </button>
      )}
    </div>
  )
}

function Bars({ level, cool }: { level: number; cool: boolean }) {
  return (
    <span className="heat-track mt-0.5 flex h-2.5 w-full max-w-16 overflow-hidden rounded-full" aria-hidden>
      {[1, 2, 3].map((step) => (
        <span key={step} className={`h-full flex-1 ${step <= level ? (cool ? "cool-fill" : "heat-fill") : ""}`} />
      ))}
    </span>
  )
}

function Toggle({ label, on, onClick }: { label: string; on: boolean; onClick: () => void }) {
  return (
    <button type="button" onClick={onClick} aria-pressed={on} className="min-h-11 rounded-full px-4 text-sm font-medium text-slate-100" style={{ background: on ? "var(--color-accent)" : "rgba(255,255,255,0.08)" }}>
      {label}{on ? " on" : " off"}
    </button>
  )
}

function Segment({ label, value, options, onPick }: { label: string; value: string; options: [string, string][]; onPick: (id: string) => void }) {
  return (
    <div className="mb-2">
      <p className="mb-1 text-xs text-slate-400">{label}</p>
      <div className="flex flex-wrap gap-1">
        {options.map(([id, text]) => (
          <button key={id} type="button" onClick={() => onPick(id)} aria-pressed={value === id} className="min-h-11 rounded-full px-3 text-sm text-slate-100" style={{ background: value === id ? "var(--color-accent)" : "rgba(255,255,255,0.08)" }}>{text}</button>
        ))}
      </div>
    </div>
  )
}
