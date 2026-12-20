import { useEffect, useState } from "react"

type Net = { ssid: string; signal?: number | null; security?: string }
type Saved = { ssid: string; priority: number; current: boolean }

export function WifiManage() {
  const [current, setCurrent] = useState<string | null>(null)
  const [signal, setSignal] = useState<number | null>(null)
  const [band, setBand] = useState<string | null>(null)
  const [state, setState] = useState<string | null>(null)
  const [networks, setNetworks] = useState<Net[]>([])
  const [saved, setSaved] = useState<Saved[]>([])
  const [ssid, setSsid] = useState("")
  const [password, setPassword] = useState("")
  const [confirm, setConfirm] = useState(false)
  const [note, setNote] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [editSsid, setEditSsid] = useState<string | null>(null)
  const [editPassword, setEditPassword] = useState("")
  const [editPriority, setEditPriority] = useState(0)
  const [forgetSsid, setForgetSsid] = useState<string | null>(null)
  const [forgetAgain, setForgetAgain] = useState(false)

  async function load() {
    const body = await fetch("/api/wifi/networks").then((res) => res.ok ? res.json() : null).catch(() => null) as {
      current?: string | null; signal?: number | null; band?: string | null; state?: string | null; networks?: Net[]; saved?: Saved[]
    } | null
    if (!body) return
    setCurrent(body.current ?? null)
    setSignal(body.signal ?? null)
    setBand(body.band ?? null)
    setState(body.state ?? null)
    setSaved(body.saved ?? [])
    const scanned = await fetch("/api/wifi/scan").then((res) => res.ok ? res.json() : null).catch(() => null) as { networks?: Net[] } | null
    if (scanned?.networks) setNetworks(scanned.networks)
  }

  useEffect(() => { void load() }, [])

  async function join() {
    if (!confirm || !ssid.trim()) return
    setBusy(true)
    setNote(null)
    try {
      const res = await fetch("/api/wifi/switch", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ ssid: ssid.trim(), confirm: true, password: password || undefined }),
      })
      const body = await res.json().catch(() => ({}))
      if (!res.ok) throw new Error(typeof body.error === "string" ? body.error : "The switch did not start.")
      setPassword("")
      setNote(body.rollback_ssid
        ? `Testing ${ssid.trim()}. If it does not connect, the Pi returns to ${body.rollback_ssid}.`
        : "Already on that network.")
    } catch (error) {
      setNote(error instanceof Error ? error.message : "Could not switch.")
    } finally {
      setBusy(false)
    }
  }

  async function saveEdit() {
    if (!editSsid) return
    setBusy(true)
    setNote(null)
    try {
      const res = await fetch("/api/wifi/edit", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ ssid: editSsid, confirm: true, priority: editPriority, password: editPassword || undefined }),
      })
      const body = await res.json().catch(() => ({}))
      if (!res.ok) throw new Error(typeof body.error === "string" ? body.error : "The change was not saved.")
      setEditPassword("")
      setEditSsid(null)
      setNote("Saved. The Pi stayed on the current network.")
      await load()
    } catch (error) {
      setNote(error instanceof Error ? error.message : "Could not save that.")
    } finally {
      setBusy(false)
    }
  }

  async function forget() {
    if (!forgetSsid) return
    const currentNet = saved.find((row) => row.ssid === forgetSsid)?.current === true
    if (currentNet && !forgetAgain) {
      setForgetAgain(true)
      return
    }
    setBusy(true)
    setNote(null)
    try {
      const res = await fetch("/api/wifi/forget", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ ssid: forgetSsid, confirm: true, confirm_current: currentNet }),
      })
      const body = await res.json().catch(() => ({}))
      if (!res.ok) throw new Error(typeof body.error === "string" ? body.error : "Could not forget that network.")
      setForgetSsid(null)
      setForgetAgain(false)
      setNote(`Forgot ${forgetSsid}.`)
      await load()
    } catch (error) {
      setNote(error instanceof Error ? error.message : "Could not forget that network.")
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="space-y-4 px-4 py-3">
      <div className="rounded-2xl border border-white/10 bg-white/[0.03] px-3 py-3">
        <p className="text-sm text-slate-300">Current network <span className="font-semibold text-slate-100">{current || "Not connected"}</span></p>
        <p className="mt-1 text-xs text-slate-500">
          {state === "connected" ? "Connected" : state === "disconnected" ? "Not connected" : "State unknown"}
          {signal != null ? ` · Signal ${signal}%` : ""}
          {band ? ` · ${band}` : ""}
        </p>
      </div>
      <p className="text-xs text-slate-500">A switch asks for confirmation and rolls back in 45 seconds if the new network does not connect. Editing a saved network does not switch or reconnect. The last working network cannot be forgotten. The password is not shown again.</p>

      {saved.length > 0 && (
        <div>
          <p className="mb-2 text-xs font-medium uppercase tracking-wider text-slate-500">Saved networks</p>
          <ul className="grid gap-2">
            {saved.map((row) => (
              <li key={row.ssid} className="rounded-xl border border-white/10 px-3 py-2">
                <div className="flex min-h-11 items-center justify-between gap-2">
                  <span className="min-w-0 truncate text-sm text-slate-100">{row.ssid}{row.current ? " · in use" : ""}</span>
                  <span className="text-xs text-slate-500">Priority {row.priority}</span>
                </div>
                <div className="flex gap-2">
                  <button type="button" className="min-h-11 rounded-full bg-white/10 px-3 text-sm text-slate-100" onClick={() => { setEditSsid(row.ssid); setEditPriority(row.priority); setEditPassword("") }}>Edit</button>
                  <button type="button" className="min-h-11 rounded-full bg-white/10 px-3 text-sm text-slate-100" onClick={() => { setForgetSsid(row.ssid); setForgetAgain(false) }}>Forget</button>
                </div>
              </li>
            ))}
          </ul>
        </div>
      )}

      {editSsid && (
        <div className="space-y-2 rounded-2xl border border-white/10 p-3">
          <p className="text-sm text-slate-100">Edit {editSsid}</p>
          <label className="block text-xs text-slate-400">Priority
            <input className="mt-1 min-h-11 w-full rounded-xl border border-white/10 bg-transparent px-3 text-sm text-slate-100" type="number" value={editPriority} onChange={(e) => setEditPriority(Number(e.target.value))} />
          </label>
          <label className="block text-xs text-slate-400">New password
            <input className="mt-1 min-h-11 w-full rounded-xl border border-white/10 bg-transparent px-3 text-sm text-slate-100" type="password" value={editPassword} onChange={(e) => setEditPassword(e.target.value)} autoComplete="new-password" placeholder="Leave blank to keep the saved password" />
          </label>
          <div className="flex gap-2">
            <button type="button" disabled={busy} className="min-h-11 rounded-full bg-blue-500 px-4 text-sm font-semibold text-white disabled:opacity-40" onClick={() => void saveEdit()}>Save without switching</button>
            <button type="button" className="min-h-11 rounded-full bg-white/10 px-4 text-sm text-slate-100" onClick={() => setEditSsid(null)}>Cancel</button>
          </div>
        </div>
      )}

      {forgetSsid && (
        <div className="space-y-2 rounded-2xl border border-amber-400/30 bg-amber-500/10 p-3">
          <p className="text-sm text-slate-100">
            {forgetAgain
              ? `${forgetSsid} is the network this page is using. Forgetting it can drop this connection.`
              : `Forget ${forgetSsid}?`}
          </p>
          <div className="flex gap-2">
            <button type="button" disabled={busy} className="min-h-11 rounded-full bg-amber-500 px-4 text-sm font-semibold text-slate-950 disabled:opacity-40" onClick={() => void forget()}>
              {saved.find((row) => row.ssid === forgetSsid)?.current && !forgetAgain ? "Continue" : "Forget network"}
            </button>
            <button type="button" className="min-h-11 rounded-full bg-white/10 px-4 text-sm text-slate-100" onClick={() => { setForgetSsid(null); setForgetAgain(false) }}>Cancel</button>
          </div>
        </div>
      )}

      {networks.length > 0 && (
        <ul className="grid gap-1">
          {networks.map((net) => (
            <li key={net.ssid}>
              <button type="button" className="flex min-h-11 w-full items-center justify-between rounded-xl px-3 text-left text-sm hover:bg-white/5" onClick={() => setSsid(net.ssid)}>
                <span className="text-slate-100">{net.ssid}</span>
                <span className="text-xs text-slate-500">{net.signal ?? ""}{net.security ? ` · ${net.security}` : ""}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
      <label className="block text-xs text-slate-400">
        Network name
        <input className="mt-1 min-h-11 w-full rounded-xl border border-white/10 bg-transparent px-3 text-sm text-slate-100" value={ssid} onChange={(e) => setSsid(e.target.value)} autoComplete="off" />
      </label>
      <label className="block text-xs text-slate-400">
        Password
        <input className="mt-1 min-h-11 w-full rounded-xl border border-white/10 bg-transparent px-3 text-sm text-slate-100" type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="new-password" />
      </label>
      <label className="flex min-h-11 items-center gap-2 text-sm text-slate-200">
        <input type="checkbox" checked={confirm} onChange={(e) => setConfirm(e.target.checked)} />
        I understand it will roll back if the new network fails
      </label>
      <button type="button" disabled={!confirm || !ssid.trim() || busy} className="min-h-11 rounded-full bg-blue-500 px-4 text-sm font-semibold text-white disabled:opacity-40" onClick={() => void join()}>
        {busy ? "Switching…" : "Switch network"}
      </button>
      {note && <p className="text-sm text-slate-300">{note}</p>}
    </div>
  )
}
