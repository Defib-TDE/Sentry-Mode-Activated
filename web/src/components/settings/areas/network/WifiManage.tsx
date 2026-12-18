import { useEffect, useState } from "react"

type Net = { ssid: string; signal?: number | null; security?: string }

export function WifiManage() {
  const [current, setCurrent] = useState<string | null>(null)
  const [networks, setNetworks] = useState<Net[]>([])
  const [ssid, setSsid] = useState("")
  const [password, setPassword] = useState("")
  const [confirm, setConfirm] = useState(false)
  const [note, setNote] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    let stop = false
    fetch("/api/wifi/networks")
      .then((res) => res.ok ? res.json() : null)
      .then((body: { current?: string | null; networks?: Net[] } | null) => {
        if (stop || !body) return
        setCurrent(body.current ?? null)
        setNetworks(body.networks ?? [])
      })
      .catch(() => {})
    return () => { stop = true }
  }, [])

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

  return (
    <div className="space-y-3 px-4 py-3">
      <p className="text-sm text-slate-300">Current network <span className="font-semibold text-slate-100">{current || "Not connected"}</span></p>
      <p className="text-xs text-slate-500">A switch asks for confirmation and rolls back in 45 seconds if the new network does not connect. The last working network cannot be forgotten. The password is not shown again.</p>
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
