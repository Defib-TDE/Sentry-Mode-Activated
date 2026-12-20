import { useEffect, useState } from "react"
import { RowButton, SettingsGroup } from "@/components/settings/rows/SettingsRows"
import { SwitchRow } from "@/components/settings/areas/footage/controls"

interface EventRow {
  ts: number
  kind: string
  device: string
  session: string
  new_device?: boolean
  remembered?: boolean
}

interface SessionRow {
  session: string
  device?: string
  created?: number
  last_seen?: number
  expires: number
  current: boolean
}

function when(ts?: number): string {
  if (!ts) return "Unknown"
  return new Date(ts * 1000).toLocaleString()
}

const LABEL: Record<string, string> = {
  login_ok: "Signed in",
  login_failed: "Sign-in failed",
  login_rate_limited: "Sign-in paused",
  logout: "Signed out",
  session_revoked: "Session ended",
  password_hash_upgrade: "Password stored as a hash",
  password_change: "Password changed",
  remembered_device: "Device remembered",
}

export function SignInAudit() {
  const [events, setEvents] = useState<EventRow[]>([])
  const [sessions, setSessions] = useState<SessionRow[]>([])
  const [filter, setFilter] = useState<"all" | "ok" | "failed">("all")
  const [device, setDevice] = useState("all")
  const [alert, setAlert] = useState<string | null>(null)

  async function load() {
    const audit = await fetch("/api/auth/audit").then((res) => res.ok ? res.json() : null).catch(() => null)
    const live = await fetch("/api/auth/sessions").then((res) => res.ok ? res.json() : null).catch(() => null)
    setEvents(audit?.events ?? [])
    setAlert(audit?.alert ?? null)
    setSessions(live?.sessions ?? [])
  }

  useEffect(() => { void load() }, [])

  const devices = [...new Set(events.map((event) => event.device).filter(Boolean))]
  const shown = events.filter((event) => (filter === "all" || (filter === "ok" ? event.kind === "login_ok" : event.kind !== "login_ok")) && (device === "all" || event.device === device)).slice().reverse()

  return (
    <>
      {alert && <p className="mx-4 mt-3 rounded-xl border border-amber-400/30 bg-amber-500/10 px-3 py-2 text-sm text-amber-100">A new device signed in: {alert}</p>}
      <SettingsGroup title="Active sessions" always>
        <div className="space-y-2 px-4 py-3">
          {sessions.length === 0 && <p className="text-sm text-slate-400">No other sessions are listed.</p>}
          {sessions.map((session) => (
            <div key={session.session} className="flex min-h-11 flex-col gap-1 rounded-xl border border-white/10 px-3 py-2 sm:flex-row sm:items-center sm:justify-between">
              <div>
                <p className="text-sm text-slate-100">{session.created ? (session.device || "Unknown device") : "Older session, details not recorded"}{session.current ? " · This browser" : ""}</p>
                <p className="text-xs text-slate-500">{session.created ? `Signed in ${when(session.created)} · Last seen ${when(session.last_seen)} · ` : ""}Expires {when(session.expires)}</p>
              </div>
              {!session.current && (
                <button type="button" className="min-h-11 text-sm text-slate-200" onClick={() => void fetch("/api/auth/sessions/revoke", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ session: session.session }) }).then(() => load())}>Sign out</button>
              )}
            </div>
          ))}
          <RowButton onClick={() => void fetch("/api/auth/sessions/revoke-others", { method: "POST" }).then(() => load())}>Sign out all other sessions</RowButton>
        </div>
      </SettingsGroup>
      <SettingsGroup title="Sign-in alerts">
        <SwitchRow settingKey="SIGNIN_ALERTS" label="Alert on a new sign-in device" hint="Off until you turn it on. The sign-in log itself is always kept." fallback="false" />
      </SettingsGroup>
      <SettingsGroup title="Recent sign-ins" always>
        <div className="space-y-2 px-4 py-3">
          <div className="flex gap-2">
            {(["all", "ok", "failed"] as const).map((id) => (
              <button key={id} type="button" aria-pressed={filter === id} className="min-h-11 rounded-full bg-white/10 px-3 text-sm text-slate-100" onClick={() => setFilter(id)}>{id === "all" ? "All" : id === "ok" ? "Signed in" : "Failed"}</button>
            ))}
          </div>
          <label className="block text-xs text-slate-400">Device
            <select aria-label="Filter sign-ins by device" className="mt-1 min-h-11 w-full rounded-xl border border-white/10 bg-transparent px-3 text-sm text-slate-100" value={device} onChange={(event) => setDevice(event.target.value)}>
              <option value="all">All devices</option>
              {devices.map((name) => <option key={name} value={name}>{name}</option>)}
            </select>
          </label>
          {shown.length === 0 && <p className="text-sm text-slate-400">No sign-ins recorded yet.</p>}
          <ul className="space-y-2">
            {shown.slice(0, 40).map((event) => (
              <li key={`${event.ts}-${event.kind}-${event.session}`} className={`rounded-xl border px-3 py-2 ${event.new_device ? "border-amber-400/40" : "border-white/10"}`}>
                <p className="text-sm text-slate-100">{LABEL[event.kind] ?? event.kind} · {event.device || "Unknown device"}</p>
                <p className="text-xs text-slate-500">{new Date(event.ts * 1000).toLocaleString()}{event.new_device ? " · New device" : ""}{event.remembered ? " · Remembered" : ""}</p>
              </li>
            ))}
          </ul>
        </div>
      </SettingsGroup>
    </>
  )
}
