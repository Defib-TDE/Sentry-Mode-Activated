import { useEffect, useState } from "react"
import { Link } from "react-router-dom"
import { Panel, Stat } from "@/components/metrics/Stat"
import type { PiStatus } from "@/lib/api"
import { formatBytes, formatTemp, formatUptime } from "@/lib/utils"
import { useUnits } from "@/lib/units"

interface Throttle {
  raw?: string
  under_voltage_now?: boolean
  under_voltage_occurred?: boolean
  throttled_now?: boolean
  throttled_occurred?: boolean
  freq_capped_now?: boolean
  freq_capped_occurred?: boolean
  soft_temp_now?: boolean
  soft_temp_occurred?: boolean
}
interface Ssd { vendor?: string; product?: string; speed_mbps?: number; driver?: string | null; usb2?: boolean }
interface ThrottleEvent { ts: number; raw: string; under_now: boolean; under_past: boolean }
interface RootFsck { recommended?: boolean; scheduled?: boolean; mount_count?: number | null; max_mount_count?: number | null }
interface PowerHealth {
  ok?: boolean
  error?: string
  throttled?: Throttle | null
  throttle_history?: ThrottleEvent[]
  undervoltage_repeat?: boolean
  root_fsck?: RootFsck | null
  ext5v_v?: number | null
  undervoltage_alarm?: boolean | null
  usb_max_current_enable?: number | null
  ssd?: Ssd[]
  shutdown?: { known?: boolean; clean?: boolean | null; summary?: string }
  watchdog?: { log_tail?: string[]; reconnects_24h?: number }
  stalls?: Array<{ name: string; age_s?: number | null; bytes?: number }>
  udc?: { state?: string | null; speed?: string | null; bound?: boolean }
}
interface DrivesStatus { archiving?: boolean; archive_work_running?: boolean; importing?: boolean }
interface StorageHealth { state?: string; device?: string | null; fstype?: string | null; mounted?: boolean; dmesg_errors?: string[] }

function toneFor(bad: boolean, warn: boolean): "ok" | "warn" | "bad" {
  if (bad) return "bad"
  if (warn) return "warn"
  return "ok"
}

export function HealthView({
  status, power, drives, storage, error, onScheduleFsck, fsckNote,
}: {
  status: PiStatus | null
  power: PowerHealth | null
  drives: DrivesStatus | null
  storage: StorageHealth | null
  error: string | null
  onScheduleFsck?: () => void
  fsckNote?: string | null
}) {
  const throttle = power?.throttled
  const underNow = !!throttle?.under_voltage_now || power?.undervoltage_alarm === true
  const underPast = !!throttle?.under_voltage_occurred
  const usb2 = (power?.ssd ?? []).filter((d) => d.usb2)
  const ext = power?.ext5v_v ?? status?.supply_voltage ?? null
  const lowRail = ext != null && ext < 4.8
  const udc = power?.udc?.state || status?.udc_state || ""
  const gadgetDown = udc !== "" && udc !== "configured"
  const unclean = power?.shutdown?.clean === false
  const stalls = power?.stalls ?? []
  const { systemTempF } = useUnits()
  const pastUnder = underPast ? "currently steady, past undervoltage events are listed" : "Power looks steady"
  const headline = underNow || lowRail ? "Undervoltage" : usb2.length ? "SSD on USB 2" : unclean ? "Last shutdown was not clean" : pastUnder
  const ssd = power?.ssd ?? []
  const ssdText = ssd.map((d) => {
    const driver = d.driver === "uas" ? "USB attached SCSI" : d.driver === "usb-storage" ? "USB storage" : d.driver || "USB drive"
    const speed = d.speed_mbps ? `${d.speed_mbps} Mbps` : "speed unread"
    return `${driver}, ${speed}`
  }).join(" · ")
  const storageDevice = storage?.device
  const ssdSub = ssd.length
    ? ssdText
    : storageDevice
      ? `${storageDevice}${storage?.state === "healthy" ? " is healthy" : ""}`
      : "No USB drive seen"

  return (
    <div className="space-y-3">
      <div>
        <h1 className="text-2xl font-bold text-slate-100">Health</h1>
        <p className="mt-0.5 text-sm text-slate-500">Pi power, the USB gadget, and the SSD link. Pairs with the Energy page.</p>
      </div>
      {error && <p className="text-sm text-amber-200">{error}</p>}

      <div className={`rounded-xl border px-4 py-3 text-sm ${underNow || lowRail ? "border-red-400/40 bg-red-500/10 text-red-100" : usb2.length || underPast || unclean || gadgetDown ? "border-amber-400/40 bg-amber-500/10 text-amber-100" : "border-emerald-400/30 bg-emerald-500/10 text-emerald-100"}`}>
        <p className="font-medium">{headline}</p>
        <p className="mt-1 text-xs opacity-80">
          {underNow && "The 5V rail is undervolting now. A USB hub or a hungry SSD does this, and the gadget drops with it. "}
          {!underNow && lowRail && "The 5V rail is under 4.8 V even though the throttle flags are clear. A hub or a hungry SSD does this. "}
          {!underNow && underPast && "Undervoltage happened earlier this boot. If the car keeps losing the drive, check the hub, cable, and Pi 5 USB current setting. "}
          {usb2.length > 0 && `Storage link is ${usb2.map((d) => `${d.speed_mbps} Mbps`).join(", ")} instead of 5000. That is a USB 2 cable, port, or hub. `}
          {gadgetDown && `Gadget state is “${udc}”, so the car is not using the drive. `}
          {unclean && "The previous shutdown did not reach the clean-release marker (often the car cutting power). "}
          {!underNow && !underPast && usb2.length === 0 && !gadgetDown && !unclean && "No undervoltage flag, and no storage device stuck at USB 2."}
        </p>
      </div>

      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Stat label="5V rail" value={ext != null ? `${ext.toFixed(2)} V` : "—"} tone={toneFor(lowRail || underNow, underPast)} sub="5 V supply" />
        <Stat label="Undervoltage" value={underNow ? "Now" : underPast ? "Earlier" : throttle ? "None" : "—"} tone={toneFor(underNow, underPast)} sub={underNow ? "Happening now" : underPast ? "Earlier this boot" : "None this boot"} />
        <Stat label="CPU" value={milli(status?.cpu_temp) > 0 ? formatTemp(milli(status?.cpu_temp), systemTempF) : "—"} tone={toneFor(milli(status?.cpu_temp) >= 80_000, milli(status?.cpu_temp) >= 70_000)} sub={status?.fan_speed ? `Fan ${status.fan_speed} RPM` : "Fan unavailable"} />
        <Stat label="Gadget" value={gadgetLabel(udc)} tone={toneFor(gadgetDown, false)} sub={power?.udc?.bound ? "Presented to the car" : "Not presented"} />
        <Stat label="Car writing" value={writeAge(status?.cam_last_write_secs)} sub={drives?.archiving || drives?.archive_work_running ? "Archive running" : "Archive idle"} />
        <Stat label="SSD link" value={ssd.length ? ssdLabel(ssd) : storageDevice ? "Storage drive" : "—"} tone={toneFor(usb2.length > 0, false)} sub={ssdSub} />
        <Stat label="Dashcam free" value={status?.free_space ? formatBytes(Number(status.free_space)) : "—"} sub={status?.total_space ? `of ${formatBytes(Number(status.total_space))}` : undefined} tone={toneFor(false, pctFree(status) < 15)} />
        <Stat label="Last shutdown" value={power?.shutdown?.clean == null ? "Unknown" : power.shutdown.clean ? "Clean" : "Not clean"} tone={toneFor(unclean, !power?.shutdown?.known)} sub={power?.shutdown?.clean == null ? "No shutdown recorded yet" : power.shutdown.clean ? "The Pi finished shutting down" : "Power was cut before shutdown finished"} />
      </div>

      <div className="grid gap-3 xl:grid-cols-2">
        <Panel title="Throttling history" hint="Bits stick until the next reboot">
          <FlagList rows={[
            ["Under-voltage now", throttle?.under_voltage_now],
            ["Under-voltage occurred", throttle?.under_voltage_occurred],
            ["Throttled now", throttle?.throttled_now],
            ["Throttled occurred", throttle?.throttled_occurred],
            ["Frequency capped now", throttle?.freq_capped_now],
            ["Frequency capped occurred", throttle?.freq_capped_occurred],
            ["Soft temperature limit now", throttle?.soft_temp_now],
            ["Soft temperature limit occurred", throttle?.soft_temp_occurred],
            ["PMIC undervoltage alarm", power?.undervoltage_alarm ?? undefined],
          ]} />
          {(power?.throttle_history?.length ?? 0) > 0 && (
            <ul className="mt-3 space-y-1 text-xs text-slate-400">
              {power!.throttle_history!.slice(-6).reverse().map((event) => (
                <li key={`${event.ts}-${event.raw}`}>
                  {new Date(event.ts * 1000).toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" })}
                  {" · "}{event.under_now ? "undervoltage now" : event.under_past ? "undervoltage earlier" : "throttle"}
                </li>
              ))}
            </ul>
          )}
          {power?.undervoltage_repeat && (
            <p className="mt-3 text-xs text-amber-200">Undervoltage has happened more than once lately. Check the power supply, the USB cable, and the Pi 5 USB current setting.</p>
          )}
          <p className="mt-3 text-xs text-slate-500">
            Pi 5 USB current limit is {power?.usb_max_current_enable == null ? "unread" : power.usb_max_current_enable === 1 ? "raised" : "at the default"}.
            {" "}<Link className="text-blue-400 hover:underline" to="/settings?area=system">Change it in Settings</Link> if a hub is sagging the rail. A reboot applies the boot file.
          </p>
        </Panel>
        <Panel title="USB gadget and the car" hint="Connected means the car sees the drive">
          <dl className="grid grid-cols-2 gap-2 text-sm">
            <Pair k="Car link" v={gadgetLabel(udc)} />
            <Pair k="Link speed" v={speedLabel(power?.udc?.speed)} />
            <Pair k="Presented" v={power?.udc?.bound ? "Yes" : "No"} />
            <Pair k="Last car write" v={writeAge(status?.cam_last_write_secs)} />
            <Pair k="Archiving" v={drives?.archiving || drives?.archive_work_running ? "Yes" : "No"} />
            <Pair k="Importing footage" v={drives?.importing ? "Yes" : "No"} />
          </dl>
          <p className="mt-3 text-xs text-slate-500">
            Watchdog reconnects in the last 24 h: {power?.watchdog?.reconnects_24h ?? 0}.
            The watchdog is off until USB watchdog is enabled in Settings. It re-presents the drive only when the car should be recording and has gone quiet.
          </p>
        </Panel>
      </div>

      <div className="grid gap-3 xl:grid-cols-2">
        <Panel title="Storage" hint={storage?.device || "Footage volume"}>
          <dl className="grid grid-cols-2 gap-2 text-sm">
            <Pair k="State" v={storage?.state || status?.storage_health?.state || "—"} />
            <Pair k="Filesystem" v={storage?.fstype || "—"} />
            <Pair k="Mounted" v={storage?.mounted == null ? "—" : storage.mounted ? "Yes" : "No"} />
            <Pair k="Snapshots" v={status?.num_snapshots || "—"} />
            <Pair k="Free" v={status?.storage_health ? formatBytes(status.storage_health.free_bytes) : "—"} />
            <Pair k="Reserve" v={status?.storage_health ? formatBytes(status.storage_health.reserve_bytes) : "—"} />
          </dl>
          {power?.root_fsck?.recommended && (
            <div className="mt-3 rounded-lg border border-amber-400/30 bg-amber-500/10 p-3 text-xs text-amber-100">
              <p>The root filesystem has reached its mount-count check. A check can run on the next reboot, only while the car is parked and nothing is archiving. Footage files are not checked.</p>
              <button type="button" className="mt-2 min-h-11 rounded-full bg-white/10 px-4 text-sm font-medium text-slate-50" onClick={onScheduleFsck} disabled={!onScheduleFsck || power.root_fsck.scheduled}>
                {power.root_fsck.scheduled ? "Check scheduled" : "Check on next reboot"}
              </button>
              {fsckNote && <p className="mt-2 text-slate-300">{fsckNote}</p>}
            </div>
          )}
          {(storage?.dmesg_errors?.length ?? 0) > 0 && (
            <ul className="mt-3 space-y-1 text-xs text-amber-200">
              {storage!.dmesg_errors!.slice(0, 4).map((line) => <li key={line}>{line}</li>)}
            </ul>
          )}
          {(power?.ssd?.length ?? 0) > 0 && (
            <ul className="mt-3 space-y-1 text-xs text-slate-400">
              {power!.ssd!.map((d) => (
                <li key={`${d.vendor}:${d.product}:${d.speed_mbps}`}>
                  {d.driver === "uas" ? "USB attached SCSI" : d.driver === "usb-storage" ? "USB storage" : d.driver || "USB drive"}
                  {d.speed_mbps ? ` · ${d.speed_mbps} Mbps` : ""}
                  {d.usb2 ? " · USB 2, a USB 3 link is about 5000 Mbps" : ""}
                </li>
              ))}
            </ul>
          )}
        </Panel>
        <Panel title="Wi-Fi">
          <dl className="grid grid-cols-2 gap-2 text-sm">
            <Pair k="Network" v={status?.wifi_ssid || "—"} />
            <Pair k="Signal" v={status?.wifi_signal_dbm != null ? `${status.wifi_signal_dbm} dBm` : status?.wifi_strength || "—"} />
            <Pair k="Address" v={status?.wifi_ip || "—"} />
            <Pair k="Uptime" v={status?.uptime ? formatUptime(Number(status.uptime)) : "—"} />
          </dl>
        </Panel>
      </div>

      <div className="grid gap-3 xl:grid-cols-2">
        <Panel title="Recent gadget stalls" hint="Written by SentryUSB when the gadget wedges">
          {(stalls.length === 0) ? <p className="text-sm text-slate-500">No gadget stall logs.</p> : (
            <ul className="space-y-1 text-sm text-slate-300">
              {stalls.map((s) => (
                <li key={s.name} className="flex justify-between gap-3 border-t border-white/5 py-1.5">
                  <span className="truncate">{s.name}</span>
                  <span className="shrink-0 tabular-nums text-slate-500">{writeAge(s.age_s ?? undefined)}</span>
                </li>
              ))}
            </ul>
          )}
        </Panel>
        <Panel title="Watchdog log" hint={power?.shutdown?.summary}>
          {(power?.watchdog?.log_tail?.length ?? 0) === 0
            ? <p className="text-sm text-slate-500">No watchdog log yet. Enable USB watchdog under Settings → System to record reconnects.</p>
            : <pre className="max-h-56 overflow-auto whitespace-pre-wrap text-xs text-slate-400">{power!.watchdog!.log_tail!.join("\n")}</pre>}
        </Panel>
      </div>
    </div>
  )
}

function milli(value: string | undefined): number {
  const n = Number(value)
  return Number.isFinite(n) ? n : 0
}
function pctFree(status: PiStatus | null): number {
  const free = Number(status?.free_space)
  const total = Number(status?.total_space)
  if (!total) return 100
  return (free / total) * 100
}
function writeAge(secs: number | undefined): string {
  if (secs == null || secs < 0) return "—"
  if (secs < 90) return `${Math.round(secs)}s ago`
  if (secs < 3600) return `${Math.round(secs / 60)} min ago`
  if (secs < 86_400) return `${Math.round(secs / 3600)} h ago`
  return `${Math.round(secs / 86_400)} d ago`
}
function gadgetLabel(state: string): string {
  if (!state) return "—"
  if (state === "configured") return "Connected"
  if (state === "not attached" || state === "not-attached") return "Unplugged"
  return "Not connected"
}
function speedLabel(speed: string | null | undefined): string {
  if (!speed) return "—"
  if (speed === "super-speed" || speed === "super-speed-plus") return "USB 3"
  if (speed === "high-speed") return "USB 2"
  if (speed === "full-speed" || speed === "low-speed") return "USB 1"
  return speed
}
function ssdLabel(ssd: Ssd[] | undefined): string {
  if (!ssd || ssd.length === 0) return "—"
  const speeds = ssd.map((d) => d.speed_mbps).filter((n): n is number => n != null && n > 0)
  if (speeds.length === 0) return "USB drive"
  const best = Math.max(...speeds)
  return ssd.some((d) => d.usb2) ? `${best} Mbps, USB 2` : `${best} Mbps`
}
function Pair({ k, v }: { k: string; v: string }) {
  return (
    <>
      <dt className="text-slate-500">{k}</dt>
      <dd className="text-right text-slate-200">{v}</dd>
    </>
  )
}
function FlagList({ rows }: { rows: Array<[string, boolean | undefined]> }) {
  return (
    <ul className="space-y-1 text-sm">
      {rows.map(([label, on]) => (
        <li key={label} className="flex items-center justify-between gap-3 border-t border-white/5 py-1">
          <span className="text-slate-400">{label}</span>
          <span className={on ? "text-amber-300" : "text-slate-500"}>{on == null ? "—" : on ? "Yes" : "No"}</span>
        </li>
      ))}
    </ul>
  )
}

export default function Health() {
  const [status, setStatus] = useState<PiStatus | null>(null)
  const [power, setPower] = useState<PowerHealth | null>(null)
  const [drives, setDrives] = useState<DrivesStatus | null>(null)
  const [storage, setStorage] = useState<StorageHealth | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [fsckNote, setFsckNote] = useState<string | null>(null)
  async function scheduleFsck() {
    setFsckNote(null)
    try {
      const res = await fetch("/api/system/fsck-next-boot", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ confirm: true }),
      })
      const body = await res.json().catch(() => ({}))
      setFsckNote(res.ok ? "Scheduled. It runs the next time the Pi boots." : (typeof body.error === "string" ? body.error : "Couldn't schedule that."))
    } catch {
      setFsckNote("Couldn't schedule that.")
    }
  }
  useEffect(() => {
    let stop = false
    const load = async () => {
      try {
        const [s, p, d, h] = await Promise.all([
          fetch("/api/status", { cache: "no-store" }).then((r) => r.ok ? r.json() : null),
          fetch("/api/system/power-health", { cache: "no-store" }).then((r) => r.ok ? r.json() : null),
          fetch("/api/drives/status", { cache: "no-store" }).then((r) => r.ok ? r.json() : null),
          fetch("/api/storage/health", { cache: "no-store" }).then((r) => r.ok ? r.json() : null),
        ])
        if (stop) return
        setStatus(s)
        setPower(p)
        setDrives(d)
        setStorage(h)
        setError(null)
      } catch (e) {
        if (!stop) setError(e instanceof Error ? e.message : "Could not load health")
      }
    }
    void load()
    const id = window.setInterval(() => { void load() }, 15_000)
    return () => { stop = true; window.clearInterval(id) }
  }, [])
  return <HealthView status={status} power={power} drives={drives} storage={storage} error={error} onScheduleFsck={() => { void scheduleFsck() }} fsckNote={fsckNote} />
}
