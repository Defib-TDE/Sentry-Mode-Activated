import { useEffect, useState } from "react"
import { RowButton, RowSwitch, SettingRow, SettingsGroup } from "@/components/settings/rows/SettingsRows"

type View = { enabled: boolean; url: string; secret_set: boolean; state: "on" | "off" }

const OFF: View = { enabled: false, url: "", secret_set: false, state: "off" }

/** The optional bridge. Off until the owner turns it on. The secret is never shown. */
export function FleetBridgeCard() {
  const [saved, setSaved] = useState<View>(OFF)
  const [enabled, setEnabled] = useState(false)
  const [url, setUrl] = useState("")
  const [secret, setSecret] = useState("")
  const [note, setNote] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    let current = true
    fetch("/api/system/fleet-bridge", { cache: "no-store" })
      .then(async (response) => {
        if (!response.ok) return OFF
        const body = await response.json() as Partial<View>
        return {
          enabled: body.enabled === true,
          url: typeof body.url === "string" ? body.url : "",
          secret_set: body.secret_set === true,
          state: body.state === "on" ? "on" as const : "off" as const,
        }
      })
      .then((view) => {
        if (!current) return
        setSaved(view)
        setEnabled(view.enabled)
        setUrl(view.url)
      })
      .catch(() => { if (current) setSaved(OFF) })
    return () => { current = false }
  }, [])

  async function save() {
    setBusy(true)
    setNote(null)
    try {
      const response = await fetch("/api/system/fleet-bridge", {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ enabled, url, secret }),
      })
      const body = await response.json().catch(() => ({}))
      if (!response.ok) throw new Error(typeof body.error === "string" ? body.error : "Couldn't save that.")
      const view = body as View
      setSaved({ ...OFF, ...view, state: view.state === "on" ? "on" : "off" })
      setSecret("")
      setNote(view.state === "on" ? "On. The address is saved on this Pi." : "Off. Nothing is sent.")
    } catch (error) {
      setNote(error instanceof Error ? error.message : "Couldn't save that.")
    } finally {
      setBusy(false)
    }
  }

  const on = saved.state === "on"
  return (
    <SettingsGroup title="Remote fallback">
      <SettingRow id="fleet-bridge" label="Bridge" hint="A separate service you run. This Sentry USB stores the address only.">
        <span className={`rounded-full px-2.5 py-1 text-xs font-semibold ${on ? "bg-blue-500/20 text-blue-200" : "bg-white/10 text-slate-300"}`}>
          {on ? "On" : "Off"}
        </span>
      </SettingRow>
      <SettingRow id="fleet-bridge-enabled" label="Use the bridge">
        <RowSwitch label="Use the bridge" checked={enabled} onChange={setEnabled} />
      </SettingRow>
      <SettingRow id="fleet-bridge-url" label="Bridge address" below={(
        <div className="space-y-2 pb-3">
          <input
            type="url"
            aria-label="Bridge address"
            placeholder="https://"
            value={url}
            onChange={(event) => setUrl(event.target.value)}
            className="h-11 w-full rounded-xl border border-white/10 bg-white/5 px-3 text-sm text-slate-50"
          />
          <input
            type="password"
            aria-label="Shared secret"
            placeholder={saved.secret_set ? "Secret saved" : "Shared secret"}
            value={secret}
            autoComplete="off"
            onChange={(event) => setSecret(event.target.value)}
            className="h-11 w-full rounded-xl border border-white/10 bg-white/5 px-3 text-sm text-slate-50"
          />
          <div className="flex items-center justify-between gap-3">
            <p className="text-xs text-slate-500">{note ?? (on ? "On. Nothing here talks to Tesla." : "Off. This Pi does not contact the bridge.")}</p>
            <RowButton disabled={busy} onClick={() => void save()}>{busy ? "Saving…" : "Save"}</RowButton>
          </div>
        </div>
      )}>
        <span className="text-xs text-slate-500">{url ? "Set" : "Not set"}</span>
      </SettingRow>
    </SettingsGroup>
  )
}