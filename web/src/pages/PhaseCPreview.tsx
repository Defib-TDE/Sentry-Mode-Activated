import { useState } from "react"
import { useSearchParams } from "react-router-dom"
import { CarControls } from "@/components/dashboard/CarControls"
import { ClimateSheet } from "@/components/dashboard/ClimateSheet"
import { KeyRoleSummary } from "@/components/settings/areas/car/BluetoothRows"
import { RowSwitch, SettingRow, SettingsGroup } from "@/components/settings/rows/SettingsRows"
import FootageArea from "@/pages/settings/areas/FootageArea"
import { SettingsShellContext } from "@/pages/settings/shellContext"
import { seedDraft } from "@/lib/settings/configDraft"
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

seedDraft({
  ARCHIVE_SYSTEM: "none",
  ARCHIVE_RECENTCLIPS: "false",
  ARCHIVE_RECENTCLIPS_DRIVING_ONLY: "false",
  ARCHIVE_SAVEDCLIPS: "true",
  ARCHIVE_SENTRYCLIPS: "true",
  ARCHIVE_TRACKMODECLIPS: "true",
  CAM_SIZE: "48G",
  MUSIC_SIZE: "0",
  LIGHTSHOW_SIZE: "0",
  BOOMBOX_SIZE: "0",
  TEMPERATURE_UNIT: "F",
})

const shell = {
  status: null,
  refreshStatus: async () => {},
  version: "2026.50.22d",
  hostname: null,
  runSetup: () => {},
  setupBusy: false,
  travelModeRequested: false,
  clearTravelModeRequest: () => {},
}

/** Local-only gallery. Not linked, and not included in a production build. */
export default function PhaseCPreview() {
  const [params] = useSearchParams()
  const screen = params.get("screen") ?? "quick"
  const [ownerOpen, setOwnerOpen] = useState(params.get("dialog") === "owner")
  return (
    <div id="phase-c-preview" className="mx-auto w-full max-w-5xl p-4">
      {screen === "quick" && <div className="mx-auto max-w-2xl"><CarControls hvacOn shiftState="Park" sentryMode="Off" portOpen={false} setpointC={21.1} climate={live} /></div>}
      {screen === "edit" && <div className="mx-auto max-w-2xl"><CarControls hvacOn shiftState="Park" sentryMode="Off" portOpen={false} setpointC={21.1} climate={live} startEditing /></div>}
      {screen === "climate" && (
        <div className="glass-card mx-auto max-w-lg p-4">
          <h2 className="mb-3 text-xl font-semibold text-slate-50">Climate</h2>
          <ClimateSheet
            live={live} shown={70} unit="°F" unitsLoaded tempF cabinC={21.1} hvacOn phase="ask" note={null}
            onStep={() => {}} onCabin={() => {}} onTurnOn={() => {}} onTurnOff={() => {}}
            onSeat={() => {}} onCool={() => {}} onWheel={() => {}} onDefrost={() => {}} onKeeper={() => {}} onOverheat={() => {}}
          />
        </div>
      )}
      {screen === "archive" && (
        <SettingsShellContext.Provider value={shell}>
          <FootageArea />
        </SettingsShellContext.Provider>
      )}
      {screen === "key" && (
        <div className={`mx-auto max-w-lg ${ownerOpen ? "pb-64" : ""}`}>
          <SettingsGroup title="Bluetooth">
            <SettingRow label="Read car data over Bluetooth">
              <RowSwitch label="Read car data over Bluetooth" checked onChange={() => {}} />
            </SettingRow>
            <div className="border-t border-white/[0.06] px-3.5 py-3">
              <KeyRoleSummary role="driver" paired working last="Climate · 8:02 PM" />
              <div className="mt-3 flex flex-wrap items-center gap-2">
                <button type="button" className="min-h-11 rounded-full px-4 text-sm font-semibold text-white" style={{ background: "var(--color-accent)" }}>Re-pair as Driver</button>
                <button type="button" className="owner-note min-h-11 text-sm font-medium" onClick={() => setOwnerOpen(true)}>Pair as Owner instead</button>
              </div>
            </div>
          </SettingsGroup>
          <SettingsGroup title="Keep the car awake">
            <SettingRow label="Keep accessory power" hint="Uses this same paired key.">
              <RowSwitch label="Keep accessory power" checked={false} onChange={() => {}} />
            </SettingRow>
            <SettingRow label="Charge schedules" hint="The car keeps these. A refusal shows as a command error.">
              <span className="t-sm">On the car</span>
            </SettingRow>
          </SettingsGroup>
          {ownerOpen && (
            <div className="fixed inset-0 z-[900] flex items-end justify-center bg-black/35 p-4">
              <div role="dialog" aria-labelledby="owner-key-title" className="glass-card w-full max-w-md rounded-3xl p-5">
                <h3 id="owner-key-title" className="text-lg font-semibold text-slate-50">Pair as Owner?</h3>
                <p className="mt-2 text-sm leading-relaxed text-slate-600">An Owner key can manage the other keys on the car. Driver is enough for climate, charging, Sentry, and the dashboard controls. Use Owner only if the car refuses a command.</p>
                <div className="mt-4 flex gap-2">
                  <button type="button" className="min-h-11 flex-1 rounded-full bg-white/10 text-sm text-slate-100" onClick={() => setOwnerOpen(false)}>Keep Driver</button>
                  <button type="button" className="min-h-11 flex-1 rounded-full bg-amber-500 text-sm font-semibold text-slate-950">Pair as Owner</button>
                </div>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  )
}
