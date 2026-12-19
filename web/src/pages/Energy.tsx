import { useEffect, useState } from "react"
import { Link } from "react-router-dom"
import {
  Bar, BarChart, CartesianGrid, Legend, Line, LineChart, ResponsiveContainer, Tooltip, XAxis, YAxis,
} from "recharts"
import { Panel, Stat } from "@/components/metrics/Stat"

export interface EnergyReport {
  ok?: boolean
  enabled?: boolean
  error?: string
  refreshing?: boolean
  generated_at?: number
  samples?: number
  calibration?: { kwh_per_rated_mi?: number; source?: string; pack_kwh_est?: number | null }
  now?: { battery_pct?: number | null; range_mi?: number | null; energy_kwh_est?: number | null; odometer_mi?: number | null }
  today?: { drive_kwh?: number; parked_kwh?: number; charge_kwh?: number; miles?: number; wh_mi?: number | null }
  drain?: Array<{ state: string; key: string; hours?: number; kwh?: number; avg_w?: number | null }>
  flags?: Array<{ kind: string; ts: number; drop_mi?: number }>
  daily?: Array<{ day: string; drive_kwh: number; miles: number; rec_kwh: number; idle_kwh: number; charge_kwh: number }>
  drives?: Array<DriveRow>
  charges?: Array<ChargeRow>
  parked?: Array<ParkedRow>
  series?: { battery?: number[][]; temps?: number[][] }
  temp_eff?: Array<{ from_f: number; to_f: number; wh_mi: number; miles: number; drives: number }>
}

interface DriveRow {
  start: number; end: number; minutes: number; miles: number; kwh?: number | null; wh_mi?: number | null
  pct_start?: number | null; pct_end?: number | null; ext_f?: number | null; hvac_pct?: number | null
  from?: string | null; to?: string | null
}
interface ChargeRow {
  start: number; end: number; minutes: number; kwh?: number | null; max_kw?: number
  pct_start?: number | null; pct_end?: number | null; drange?: number | null
}
interface ParkedRow { start: number; end: number; hours: number; kwh: number; avg_w?: number | null; rec_h?: number }

const AXIS = { fill: "#64748b", fontSize: 11 }
const GRID = "#1e293b"

function num(value: number | null | undefined, digits = 1): string {
  if (value == null || Number.isNaN(value)) return "—"
  return value.toLocaleString(undefined, { maximumFractionDigits: digits, minimumFractionDigits: 0 })
}
function when(ts: number): string {
  return new Date(ts * 1000).toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" })
}
function dayLabel(day: string): string {
  const [y, m, d] = day.split("-").map(Number)
  if (!y || !m || !d) return day
  return new Date(y, m - 1, d).toLocaleDateString(undefined, { month: "short", day: "numeric" })
}

export function EnergyView({ data, error, refreshing = false }: { data: EnergyReport | null; error: string | null; refreshing?: boolean }) {
  const [table, setTable] = useState<"drives" | "charging" | "parked" | "temp">("drives")
  if (!data && !error) {
    return <Page><p className="text-sm text-slate-500">Reading telemetry…</p></Page>
  }
  if (data && data.enabled === false) {
    return (
      <Page>
        <p className="max-w-xl text-sm text-slate-400">
          The Energy page is off. Turn it on under{" "}
          <Link className="text-blue-400 hover:underline" to="/settings?area=system">Settings → System</Link>
          {" "}to estimate kWh per drive, Wh/mi, and parked Sentry drain from rated range.
        </p>
      </Page>
    )
  }
  if (error || data?.ok === false) {
    return <Page><p className="text-sm text-amber-200">{error || data?.error || "Energy data is unavailable."}</p></Page>
  }
  if (!data) return <Page><p className="text-sm text-slate-500">Reading telemetry…</p></Page>

  const daily = (data.daily ?? []).slice(-21).map((d) => ({
    ...d, label: dayLabel(d.day), parked_kwh: Math.round((d.rec_kwh + d.idle_kwh) * 100) / 100,
  }))
  const battery = (data.series?.battery ?? []).slice(-400).map((p) => ({
    t: p[0] * 1000, pct: p[1], range: p[2],
  }))
  const drives = [...(data.drives ?? [])].reverse().slice(0, 40)
  const wh = drives.filter((d) => d.wh_mi != null && d.miles >= 1).slice(0, 16).reverse()
  const lastCharge = [...(data.charges ?? [])].at(-1)
  const lastParked = [...(data.parked ?? [])].at(-1)
  const k = data.calibration?.kwh_per_rated_mi

  return (
    <Page sub={data.calibration?.source} asOf={data.generated_at} refreshing={refreshing || data.refreshing}>
      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Stat label="Battery" value={data.now?.battery_pct != null ? `${num(data.now.battery_pct, 0)}%` : "—"} sub={data.now?.range_mi != null ? `${num(data.now.range_mi)} rated mi` : undefined} />
        <Stat label="Estimated left" value={data.now?.energy_kwh_est != null ? `${num(data.now.energy_kwh_est)} kWh` : "—"} sub={data.calibration?.pack_kwh_est != null ? `pack ~${num(data.calibration.pack_kwh_est)} kWh` : undefined} />
        <Stat label="Today" value={data.today?.drive_kwh != null ? `${num(data.today.drive_kwh)} kWh` : "—"} sub={`${num(data.today?.miles)} mi · parked ${num(data.today?.parked_kwh)} · charged ${num(data.today?.charge_kwh)}`} />
        <Stat label="Wh per mile" value={data.today?.wh_mi != null ? `${data.today.wh_mi}` : "—"} sub={k != null ? `${num(k, 3)} kWh per rated mile` : undefined} />
        <Stat label="Parked drain" value={lastParked?.avg_w != null ? `${lastParked.avg_w} W` : "—"} sub={lastParked ? `${num(lastParked.kwh)} kWh over ${num(lastParked.hours)} h` : "No parked period yet"} />
        <Stat label="Last charge" value={lastCharge?.kwh != null ? `${num(lastCharge.kwh)} kWh` : "—"} sub={lastCharge ? when(lastCharge.start) : undefined} />
        <Stat label="Sentry / recording" value={drainValue(data, "rec")} sub="while the car was writing" />
        <Stat label="Not recording" value={drainValue(data, "idle")} sub="Awake, dashcam quiet" />
      </div>
      <DrainNotes data={data} />

      <div className="grid gap-3 xl:grid-cols-2">
        <Panel title="Battery and rated range" hint="Downsampled from telemetry">
          <div className="h-56">
            <ResponsiveContainer width="100%" height="100%">
              <LineChart data={battery} margin={{ top: 8, right: 8, left: 0, bottom: 0 }}>
                <CartesianGrid stroke={GRID} strokeDasharray="3 3" vertical={false} />
                <XAxis dataKey="t" type="number" domain={["dataMin", "dataMax"]} tick={AXIS} tickFormatter={(t) => new Date(t).toLocaleDateString(undefined, { month: "short", day: "numeric" })} minTickGap={32} />
                <YAxis yAxisId="pct" tick={AXIS} width={36} domain={[0, 100]} />
                <YAxis yAxisId="mi" orientation="right" tick={AXIS} width={40} />
                <Tooltip labelFormatter={(t) => new Date(Number(t)).toLocaleString()} contentStyle={tipStyle} />
                <Line yAxisId="pct" dataKey="pct" name="Battery %" stroke="#60a5fa" dot={false} strokeWidth={2} isAnimationActive={false} />
                <Line yAxisId="mi" dataKey="range" name="Rated mi" stroke="#34d399" dot={false} strokeWidth={2} isAnimationActive={false} />
              </LineChart>
            </ResponsiveContainer>
          </div>
        </Panel>
        <Panel title="Daily energy" hint="Driving, parked, and charging">
          <div className="h-56">
            <ResponsiveContainer width="100%" height="100%">
              <BarChart data={daily} margin={{ top: 8, right: 8, left: 0, bottom: 0 }}>
                <CartesianGrid stroke={GRID} strokeDasharray="3 3" vertical={false} />
                <XAxis dataKey="label" tick={AXIS} minTickGap={16} />
                <YAxis tick={AXIS} width={36} />
                <Tooltip contentStyle={tipStyle} />
                <Legend wrapperStyle={{ fontSize: 12 }} />
                <Bar dataKey="drive_kwh" name="Driving" stackId="e" fill="#60a5fa" isAnimationActive={false} />
                <Bar dataKey="parked_kwh" name="Parked" stackId="e" fill="#fbbf24" isAnimationActive={false} />
                <Bar dataKey="charge_kwh" name="Charged" fill="#34d399" isAnimationActive={false} />
              </BarChart>
            </ResponsiveContainer>
          </div>
        </Panel>
      </div>

      <Panel title="Wh/mi by drive" hint="Estimated from the rated-range change">
        <div className="h-48">
          <ResponsiveContainer width="100%" height="100%">
            <BarChart data={wh.map((d) => ({ name: when(d.start), wh: d.wh_mi }))}>
              <CartesianGrid stroke={GRID} strokeDasharray="3 3" vertical={false} />
              <XAxis dataKey="name" tick={AXIS} interval={0} angle={-30} height={56} textAnchor="end" />
              <YAxis tick={AXIS} width={40} />
              <Tooltip contentStyle={tipStyle} />
              <Bar dataKey="wh" name="Wh/mi" fill="#a78bfa" radius={[3, 3, 0, 0]} isAnimationActive={false} />
            </BarChart>
          </ResponsiveContainer>
        </div>
      </Panel>

      <Panel title="Details" hint={table === "drives" ? "Location names only. Coordinates stay in the telemetry database." : table === "parked" ? "Sentry is when the car wrote the drive within 2 minutes" : undefined}>
        <div className="mb-3 flex flex-wrap gap-1" role="tablist" aria-label="Energy tables">
          {([
            ["drives", "Drives"],
            ["charging", "Charging"],
            ["parked", "Parked"],
            ["temp", "Temperature"],
          ] as const).map(([id, label]) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={table === id}
              onClick={() => setTable(id)}
              className={table === id ? "rounded-lg bg-blue-500/15 px-3 py-1.5 text-xs font-medium text-blue-300" : "rounded-lg px-3 py-1.5 text-xs font-medium text-slate-400 hover:bg-white/5"}
            >
              {label}
            </button>
          ))}
        </div>
        {table === "drives" && (
          <Table
            head={["When", "Route", "Miles", "Min", "kWh", "Wh/mi", "Battery", "Out °F", "Climate"]}
            rows={drives.map((d) => [
              when(d.start),
              [d.from, d.to].filter(Boolean).join(" → ") || "—",
              num(d.miles), String(d.minutes), num(d.kwh), d.wh_mi != null ? String(d.wh_mi) : "—",
              d.pct_start != null ? `${num(d.pct_start, 0)}→${num(d.pct_end, 0)}` : "—",
              num(d.ext_f, 0), d.hvac_pct != null ? `${d.hvac_pct}%` : "—",
            ])}
          />
        )}
        {table === "charging" && (
          <Table
            head={["When", "Min", "kWh", "kW", "Battery", "Rated mi"]}
            rows={[...(data.charges ?? [])].reverse().slice(0, 20).map((c) => [
              when(c.start), String(c.minutes), num(c.kwh), num(c.max_kw, 0),
              c.pct_start != null ? `${num(c.pct_start, 0)}→${num(c.pct_end, 0)}` : "—",
              num(c.drange),
            ])}
          />
        )}
        {table === "parked" && (
          <Table
            head={["When", "Hours", "kWh", "W", "Recording h"]}
            rows={[...(data.parked ?? [])].reverse().slice(0, 20).map((p) => [
              when(p.start), num(p.hours), num(p.kwh), p.avg_w != null ? String(p.avg_w) : "—", num(p.rec_h),
            ])}
          />
        )}
        {table === "temp" && (
          <Table
            head={["°F", "Wh/mi", "Miles", "Drives"]}
            rows={(data.temp_eff ?? []).map((b) => [`${b.from_f}–${b.to_f}`, String(b.wh_mi), num(b.miles), String(b.drives)])}
          />
        )}
      </Panel>
    </Page>
  )
}

function DrainNotes({ data }: { data: EnergyReport }) {
  const extra = (data.drain ?? []).filter((row) => (row.key === "climate" || row.key === "asleep") && (row.kwh ?? 0) > 0)
  const flags = data.flags ?? []
  if (extra.length === 0 && flags.length === 0) return null
  return (
    <div className="glass-card flex flex-wrap gap-2 px-4 py-3 text-sm text-slate-300">
      {extra.map((row) => (
        <span key={row.key} className="rounded-full bg-white/5 px-3 py-1">
          {row.state} {num(row.kwh)} kWh{row.avg_w != null ? ` · ${row.avg_w} W` : ""}
        </span>
      ))}
      {flags.length > 0 && <span className="text-slate-400">A single parked range drop looked too large to count.</span>}
    </div>
  )
}

function drainValue(data: EnergyReport, key: string): string {
  const row = data.drain?.find((d) => d.key === key)
    ?? (key === "idle" ? data.drain?.find((d) => d.key === "awake") : undefined)
  if (!row) return "—"
  return `${num(row.kwh)} kWh`
}

const tipStyle = { background: "#0f172a", border: "1px solid rgba(255,255,255,0.08)", borderRadius: 8, fontSize: 12 }

function Page({ children, sub, asOf, refreshing }: { children: React.ReactNode; sub?: string; asOf?: number; refreshing?: boolean }) {
  return (
    <div className="space-y-3">
      <div>
        <h1 className="text-2xl font-bold text-slate-100">Energy</h1>
        <p className="mt-0.5 text-sm text-slate-500">
          {asOf ? `As of ${when(asOf)}. ` : ""}
          {refreshing ? "Refreshing. " : ""}
          {sub || "Estimated from rated range. The car does not report pack kWh."}
        </p>
      </div>
      {children}
    </div>
  )
}

function Table({ head, rows }: { head: string[]; rows: string[][] }) {
  if (rows.length === 0) return <p className="text-sm text-slate-500">Nothing in this window yet.</p>
  return (
    <div className="overflow-x-auto">
      <table className="w-full text-left text-sm">
        <thead>
          <tr className="text-[11px] uppercase tracking-wide text-slate-500">
            {head.map((h) => <th key={h} className="whitespace-nowrap px-2 py-1 font-medium">{h}</th>)}
          </tr>
        </thead>
        <tbody>
          {rows.map((row, i) => (
            <tr key={i} className="border-t border-white/5 text-slate-200">
              {row.map((cell, j) => <td key={j} className="whitespace-nowrap px-2 py-1.5 tabular-nums">{cell}</td>)}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}

const ENERGY_CACHE = "sentryusb-energy-report"
let memoryReport: EnergyReport | null = null

function readEnergyCache(): EnergyReport | null {
  if (memoryReport?.ok) return memoryReport
  try {
    const parsed = JSON.parse(sessionStorage.getItem(ENERGY_CACHE) ?? "") as EnergyReport
    return parsed?.ok ? parsed : null
  } catch {
    return null
  }
}

function rememberEnergy(body: EnergyReport) {
  if (!body.ok) return
  memoryReport = body
  try { sessionStorage.setItem(ENERGY_CACHE, JSON.stringify(body)) } catch { /* private mode */ }
}

export default function Energy() {
  const [data, setData] = useState<EnergyReport | null>(() => readEnergyCache())
  const [error, setError] = useState<string | null>(null)
  const [refreshing, setRefreshing] = useState(() => readEnergyCache() != null)
  useEffect(() => {
    let stop = false
    const load = () => {
      if (!stop && data) setRefreshing(true)
      fetch("/api/energy", { cache: "no-store" })
        .then((res) => { if (!res.ok) throw new Error(`Could not load energy (${res.status})`); return res.json() })
        .then((body: EnergyReport) => {
          if (stop) return
          if (body.ok) rememberEnergy(body)
          setData(body)
          setRefreshing(false)
          setError(null)
        })
        .catch((e: unknown) => { if (!stop) { setRefreshing(false); setError(e instanceof Error ? e.message : "Could not load energy") } })
    }
    load()
    const id = window.setInterval(load, 60_000)
    return () => { stop = true; window.clearInterval(id) }
  }, [])
  return <EnergyView data={data} error={error} refreshing={refreshing} />
}
