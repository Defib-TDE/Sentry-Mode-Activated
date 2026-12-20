import { useState } from "react"
import { SettingsGroup } from "@/components/settings/rows/SettingsRows"

/** Owner-triggered. Nothing runs until the preview and the confirm step. */
export function PlaceBackfill() {
  const [preview, setPreview] = useState<{ drives: number; endpoints: number } | null>(null)
  const [confirm, setConfirm] = useState(false)
  const [note, setNote] = useState<string | null>(null)
  const [backup, setBackup] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  async function look() {
    setBusy(true)
    setNote(null)
    try {
      const body = await fetch("/api/drives/place-backfill").then((res) => res.json())
      setPreview({ drives: body.drives ?? 0, endpoints: body.endpoints ?? 0 })
      setConfirm(false)
    } catch {
      setNote("The preview could not be loaded.")
    } finally {
      setBusy(false)
    }
  }

  async function run() {
    if (!confirm) return
    setBusy(true)
    setNote(null)
    try {
      const res = await fetch("/api/drives/place-backfill", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ confirm: true }) })
      const body = await res.json().catch(() => ({}))
      if (!res.ok) throw new Error(typeof body.error === "string" ? body.error : "The fill did not finish.")
      setBackup(typeof body.backup === "string" ? body.backup : null)
      setNote(`Updated ${body.updated ?? 0} endpoints.`)
      setPreview(null)
    } catch (error) {
      setNote(error instanceof Error ? error.message : "The fill did not finish.")
    } finally {
      setBusy(false)
    }
  }

  return (
    <SettingsGroup title="Drives data">
      <div className="space-y-3 px-4 py-3">
        <p className="text-sm text-slate-300">Fill in missing place names for drives that only have GPS. This never runs on its own.</p>
        <button type="button" disabled={busy} className="min-h-11 rounded-full bg-white/10 px-4 text-sm text-slate-100 disabled:opacity-40" onClick={() => void look()}>Preview missing names</button>
        {preview && (
          <div className="space-y-2 rounded-2xl border border-white/10 p-3">
            <p className="text-sm text-slate-100">{preview.drives} drives, {preview.endpoints} endpoints.</p>
            <p className="text-xs text-slate-400">Confirming sends those endpoint coordinates to OpenStreetMap Nominatim. The drive database is backed up on the Pi first.</p>
            <label className="flex min-h-11 items-center gap-2 text-sm text-slate-200">
              <input type="checkbox" checked={confirm} onChange={(event) => setConfirm(event.target.checked)} />
              I understand the coordinates are sent to that outside service
            </label>
            <button type="button" disabled={!confirm || busy || preview.endpoints === 0} className="min-h-11 rounded-full px-4 text-sm font-semibold text-white disabled:opacity-40" style={{ background: "var(--color-accent)" }} onClick={() => void run()}>Fill in missing place names</button>
          </div>
        )}
        {note && <p className="text-sm text-slate-300">{note}</p>}
        {backup && <a className="inline-flex min-h-11 items-center text-sm text-blue-300" href={`/api/drives/place-backfill/backup?name=${encodeURIComponent(backup)}`}>Download the backup</a>}
      </div>
    </SettingsGroup>
  )
}
