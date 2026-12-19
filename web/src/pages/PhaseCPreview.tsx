import { useState } from "react"
import { CarControls } from "@/components/dashboard/CarControls"
import { BluetoothRows } from "@/components/settings/areas/car/BluetoothRows"
import FootageArea from "@/pages/settings/areas/FootageArea"
import { SettingsShellContext } from "@/pages/settings/shellContext"
import type { ClimateLive } from "@/lib/climateLive"

const live: ClimateLive = {
  fan: 3,
  auto: true,
  front_defrost: false,
  rear_defrost: false,
  max_defrost: false,
  wheel: true,
  seats: { fl: 2, fr: 0, rl: 1, rc: 0, rr: 0 },
  cool: { fl: 0, fr: 1 },
  keeper: "off",
  overheat: "fan",
}

/** Local-only gallery for screenshots. It is not linked from the app. */
export default function PhaseCPreview() {
  const [owner, setOwner] = useState(false)
  return (
    <div className="space-y-8 p-4">
      <section id="quick-row">
        <CarControls hvacOn shiftState="Park" sentryMode="Off" portOpen={false} setpointC={21} climate={live} />
      </section>
      <section id="archive">
        <SettingsShellContext.Provider value={{ status: null, refreshStatus: async () => {}, version: null, hostname: null, runSetup: () => {}, setupBusy: false, travelModeRequested: false, clearTravelModeRequest: () => {} }}>
          <FootageArea />
        </SettingsShellContext.Provider>
      </section>
      <section id="key-role">
        <button type="button" className="mb-3 min-h-11 rounded-full bg-white/10 px-4 text-sm text-slate-100" onClick={() => setOwner((value) => !value)}>{owner ? "Show Driver" : "Show Owner warning"}</button>
        <PreviewKey owner={owner} />
        <BluetoothRows />
      </section>
    </div>
  )
}

function PreviewKey({ owner }: { owner: boolean }) {
  return (
    <div className="glass-card mb-4 px-4 py-3">
      <div className="flex items-start justify-between">
        <div>
          <p className="text-sm font-medium text-slate-100">Key role · {owner ? "Owner" : "Driver"}</p>
          <p className="mt-1 text-xs text-slate-400">Paired and working · last command {owner ? "2:14 PM" : "8:02 PM"}</p>
        </div>
        <span className="inline-flex h-6 w-6 items-center justify-center rounded-full text-sm text-emerald-300" aria-label="Working">✓</span>
      </div>
      {owner && <p className="mt-2 text-xs leading-relaxed text-amber-200">This key is Owner. Driver is enough for the dashboard and does not manage other keys. Re-pair as Driver when you are ready. The current pairing is left as it is.</p>}
      {owner && (
        <div className="fixed inset-0 z-[900] flex items-end justify-center bg-black/60 p-4 sm:items-center">
          <div role="dialog" aria-labelledby="owner-key-title" className="glass-card w-full max-w-md rounded-3xl p-5">
            <h3 id="owner-key-title" className="text-lg font-semibold text-slate-50">Pair as Owner?</h3>
            <p className="mt-2 text-sm leading-relaxed text-slate-300">An Owner key can manage the other keys on the car. Driver is enough for climate, charging, Sentry, and the dashboard controls. Use Owner only if the car refuses a command.</p>
            <div className="mt-4 flex gap-2">
              <button type="button" className="min-h-11 flex-1 rounded-full bg-white/10 text-sm text-slate-100">Keep Driver</button>
              <button type="button" className="min-h-11 flex-1 rounded-full bg-amber-500 text-sm font-semibold text-slate-950">Pair as Owner</button>
            </div>
          </div>
        </div>
      )}
    </div>
  )
}
