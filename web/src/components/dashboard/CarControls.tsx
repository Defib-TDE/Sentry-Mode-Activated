import { useState } from "react"

type Command = "climate_on" | "climate_off" | "set_temp" | "sentry_on" | "sentry_off" | "charge_port_open" | "charge_port_close"

const COPY: Record<Command, { title: string; detail: string }> = {
  climate_on: { title: "Turn climate on?", detail: "This can wake the car." },
  climate_off: { title: "Turn climate off?", detail: "The cabin will stop heating or cooling." },
  set_temp: { title: "Set the cabin temperature?", detail: "This can wake the car." },
  sentry_on: { title: "Turn Sentry on?", detail: "This can wake the car." },
  sentry_off: { title: "Turn Sentry off?", detail: "The car will stop recording until you turn it back on." },
  charge_port_open: { title: "Open the charge port?", detail: "This can wake the car." },
  charge_port_close: { title: "Close the charge port?", detail: "This can wake the car." },
}

export function CarControls({
  sentryQuiet,
  limit,
  amps,
}: {
  sentryQuiet: boolean
  limit: number | null
  amps: number | null
}) {
  const [pending, setPending] = useState<Command | null>(null)
  const [phase, setPhase] = useState<"ask" | "sending" | "sent" | "failed">("ask")
  const [note, setNote] = useState<string | null>(null)
  const [temp, setTemp] = useState(21)

  function ask(command: Command) {
    setPending(command)
    setPhase("ask")
    setNote(null)
  }

  async function send() {
    if (!pending) return
    setPhase("sending")
    setNote(null)
    try {
      const res = await fetch("/api/car/command", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ command: pending, confirm: true, value: pending === "set_temp" ? temp : undefined }),
      })
      const body = await res.json().catch(() => ({}))
      if (!res.ok) throw new Error(typeof body.error === "string" ? body.error : "The car did not accept that.")
      setPhase("sent")
      setNote("Sent. The car confirms it on the next reading.")
    } catch (error) {
      setPhase("failed")
      setNote(error instanceof Error ? error.message : "Could not send that.")
    }
  }

  return (
    <section aria-label="Car controls" className="glass-card p-4 sm:p-5">
      <div className="flex items-baseline justify-between gap-3">
        <h2 className="text-base font-semibold text-slate-100">Controls</h2>
        <p className="text-xs text-slate-500">Each one asks before it wakes the car.</p>
      </div>
      <div className="mt-4 grid grid-cols-2 gap-2 sm:grid-cols-3">
        <Tile label="Climate" value="On or off" onClick={() => ask("climate_on")} />
        <Tile label="Sentry" value={sentryQuiet ? "Quiet" : "Watching"} onClick={() => ask(sentryQuiet ? "sentry_on" : "sentry_off")} />
        <Tile label="Charge port" value="Open" onClick={() => ask("charge_port_open")} />
      </div>
      <div className="mt-4 flex flex-wrap items-center gap-3">
        <label className="text-sm text-slate-300">
          Cabin {temp.toFixed(1)}°C
          <input className="ml-3 min-h-11 w-40 align-middle accent-blue-400" type="range" min={15} max={28} step={0.5} value={temp} aria-label="Cabin temperature" onChange={(e) => setTemp(Number(e.target.value))} />
        </label>
        <button type="button" className="min-h-11 rounded-full bg-blue-500/15 px-4 text-sm font-medium text-blue-200" onClick={() => ask("set_temp")}>
          Set temperature
        </button>
        <button type="button" className="min-h-11 rounded-full px-3 text-sm text-slate-400" onClick={() => ask("climate_off")}>Climate off</button>
        <button type="button" className="min-h-11 rounded-full px-3 text-sm text-slate-400" onClick={() => ask("charge_port_close")}>Close port</button>
        <p className="text-xs text-slate-500">Charge limit {limit ?? "—"}% · {amps ?? "—"} A stays on the battery card.</p>
      </div>
      {pending && (
        <div className="fixed inset-0 z-[600] flex items-end justify-center bg-black/50 p-4 sm:items-center" role="dialog" aria-modal="true" aria-labelledby="car-confirm-title">
          <div className="glass-card w-full max-w-sm p-5">
            <h3 id="car-confirm-title" className="text-lg font-semibold text-slate-50">{COPY[pending].title}</h3>
            <p className="mt-1 text-sm text-slate-400">{COPY[pending].detail}</p>
            {note && <p className={`mt-3 text-sm ${phase === "failed" ? "text-rose-300" : "text-blue-200"}`}>{note}</p>}
            <div className="mt-5 flex gap-2">
              <button type="button" className="min-h-11 flex-1 rounded-full bg-white/10 text-sm font-medium text-slate-100" onClick={() => setPending(null)}>Close</button>
              <button type="button" disabled={phase === "sending" || phase === "sent"} className="min-h-11 flex-1 rounded-full bg-blue-500 text-sm font-semibold text-white disabled:opacity-60" onClick={() => void send()}>
                {phase === "sending" ? "Sending…" : phase === "sent" ? "Sent" : "Confirm"}
              </button>
            </div>
          </div>
        </div>
      )}
    </section>
  )
}

function Tile({ label, value, onClick }: { label: string; value: string; onClick: () => void }) {
  return (
    <button type="button" onClick={onClick} className="min-h-16 rounded-2xl bg-white/[0.04] px-3 py-3 text-left transition active:scale-[0.98] hover:bg-white/[0.07]">
      <span className="block text-[11px] uppercase tracking-wide text-slate-500">{label}</span>
      <span className="mt-1 block text-base font-semibold text-slate-100">{value}</span>
    </button>
  )
}
