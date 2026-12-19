import { useEffect, useState } from "react"
import { BlePairButton } from "@/components/settings/sections/BlePairButton"
import { RowError, RowSwitch, SettingRow, SettingsBlock } from "@/components/settings/rows/SettingsRows"
import { configDraft } from "@/lib/settings/configDraft"
import { wsClient } from "@/lib/ws"

/** Bluetooth car data on or off (`BLE_ENABLED`), saved now as the Pi's own switch does. */
export function KeyRoleSummary({ role, paired, working, last }: { role: "driver" | "owner" | null; paired: boolean; working: boolean; last: string | null }) {
  const roleLabel = role === "driver" ? "Driver" : role === "owner" ? "Owner" : "Not recorded"
  return (
    <div className="key-card rounded-2xl border border-white/10 bg-white/[0.03] px-4 py-3">
      <div className="flex items-start justify-between gap-3">
        <div>
          <p className="text-sm font-semibold text-slate-100">Key role · {roleLabel}</p>
          <p className="mt-1 text-sm text-slate-500">{paired ? "Paired" : "Not paired"}{working ? " and working" : ""}{last ? ` · last command ${last}` : ""}</p>
        </div>
        {working && <span className="mt-0.5 inline-flex h-7 w-7 items-center justify-center rounded-full bg-emerald-500/20 text-sm font-semibold text-emerald-600" aria-label="Working">✓</span>}
      </div>
      {role === "owner" && <p className="owner-note mt-2 text-sm leading-relaxed">This key is Owner. Driver is enough for the dashboard and does not manage other keys. Re-pair as Driver when you are ready. The current pairing is left as it is.</p>}
      {role === "driver" && <p className="mt-2 text-sm leading-relaxed text-slate-500">Keep Accessory Power and the charge schedules use this same login. If the car refuses one, the command says so.</p>}
    </div>
  )
}

function KeyRoleCard() {
  const [role, setRole] = useState<string | null>(null)
  const [paired, setPaired] = useState(false)
  const [last, setLast] = useState<{ ts?: number | null; command?: string | null } | null>(null)
  const [ok, setOk] = useState(false)
  useEffect(() => {
    let stop = false
    Promise.all([
      fetch("/api/system/ble-key-role").then((response) => response.json()).catch(() => ({})),
      fetch("/api/system/ble-connected").then((response) => response.json()).catch(() => ({})),
    ]).then(([roleBody, healthBody]) => {
      if (stop) return
      setRole(typeof roleBody.role === "string" ? roleBody.role : null)
      setPaired(Boolean(roleBody.paired))
      setLast(roleBody.last_command ?? null)
      setOk(healthBody.health?.severity === "green")
    })
    return () => { stop = true }
  }, [])
  const when = last?.ts ? new Date(last.ts * 1000).toLocaleString() : null
  const known = role === "driver" || role === "owner" ? role : null
  return (
    <div className="settings-flat border-t border-white/[0.06] px-4 py-3">
      <KeyRoleSummary role={known} paired={paired} working={ok} last={when} />
    </div>
  )
}

function useBleTelemetry() {
  const [enabled, setEnabled] = useState<boolean | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    let alive = true
    fetch("/api/system/ble-enabled")
      .then((response) => response.json())
      .then((data) => { if (alive) setEnabled(Boolean(data?.enabled)) })
      .catch(() => { if (alive) setEnabled(false) })
    return () => { alive = false }
  }, [])

  async function set(next: boolean): Promise<boolean> {
    setBusy(true)
    setError(null)
    try {
      const response = await fetch("/api/system/ble-enabled", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ enabled: next }),
      })
      if (!response.ok) {
        const data = await response.json().catch(() => ({}))
        throw new Error(data.error || "Failed to update")
      }
      setEnabled(next)
      // The Pi wrote sentryusb.conf itself; read it back so the draft has it.
      void configDraft.load()
      return true
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : "Failed to update")
      return false
    } finally {
      setBusy(false)
    }
  }

  return { enabled, busy, error, set }
}

/**
 * Bluetooth car data and pairing. Pairing (VIN, Driver key, live data,
 * adapter picker, clock notice) stays the existing card: it reads whether
 * Bluetooth is on once, so it is remounted after the switch changes.
 */
export function BluetoothRows({ onTelemetryChange }: { onTelemetryChange?: (enabled: boolean | null) => void }) {
  const telemetry = useBleTelemetry()
  const [pairingKey, setPairingKey] = useState(0)

  useEffect(() => { onTelemetryChange?.(telemetry.enabled) }, [telemetry.enabled, onTelemetryChange])

  // Pairing saves the VIN to sentryusb.conf itself; read it back so the
  // keep-awake check sees it.
  useEffect(() => {
    const reload = () => { void configDraft.load() }
    const offStatus = wsClient.subscribe("ble_status", reload)
    const offInstall = wsClient.subscribe("ble_install_status", reload)
    return () => { offStatus(); offInstall() }
  }, [])

  return (
    <>
      <SettingRow id="car-ble-telemetry" label="Read car data over Bluetooth"
        below={telemetry.error && <RowError>{telemetry.error}</RowError>}>
        <RowSwitch label="Read car data over Bluetooth" checked={telemetry.enabled === true}
          disabled={telemetry.busy || telemetry.enabled === null}
          onChange={(next) => { void telemetry.set(next).then((ok) => { if (ok) setPairingKey((key) => key + 1) }) }} />
      </SettingRow>
      <SettingsBlock id="car-key-role">
        <KeyRoleCard />
      </SettingsBlock>
      <SettingsBlock id="car-ble-pairing">
        {/* The pairing card, drawn flat inside the group's box. */}
        <div className="settings-flat -mt-px border-t border-white/[0.06]">
          <BlePairButton key={pairingKey} />
        </div>
      </SettingsBlock>
    </>
  )
}
