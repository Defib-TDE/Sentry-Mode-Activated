import { useEffect, useState } from "react"
import { Link } from "react-router-dom"

interface DriveClip {
  id: string
  start: string
  end: string
  path: string
  files: string[]
}

function stampMs(stamp: string): number {
  const match = stamp.match(/^(\d{4})-(\d{2})-(\d{2})_(\d{2})-(\d{2})-(\d{2})$/)
  if (!match) return Number.NaN
  return Date.UTC(+match[1], +match[2] - 1, +match[3], +match[4], +match[5], +match[6])
}

/** Small front-camera player for one trip. The rest of the cameras wait until the full viewer. */
export function TripPlayer({ startTime, endTime, onClose }: { startTime: string; endTime: string; onClose: () => void }) {
  const [drive, setDrive] = useState<DriveClip | null | undefined>(undefined)
  const [src, setSrc] = useState<string | null>(null)

  useEffect(() => {
    let stop = false
    fetch("/api/clips/drives")
      .then((res) => res.ok ? res.json() : null)
      .then((body: { drives?: DriveClip[] } | null) => {
        if (stop) return
        const start = Date.parse(startTime)
        const end = Date.parse(endTime)
        const match = (body?.drives ?? []).find((item) => {
          const from = stampMs(item.start)
          const to = stampMs(item.end) + 60_000
          return Number.isFinite(from) && from <= end && to >= start
        }) ?? null
        setDrive(match)
        const front = match?.files.find((file) => file.endsWith("-front.mp4"))
        setSrc(front && match ? `${match.path}/${front}` : null)
      })
      .catch(() => { if (!stop) setDrive(null) })
    return () => { stop = true }
  }, [startTime, endTime])

  return (
    <div className="fixed inset-0 z-[800] flex items-end justify-center bg-black/60 p-3 sm:items-center" role="presentation" onClick={onClose}>
      <div role="dialog" aria-modal="true" aria-label="Drive footage" className="glass-card w-full max-w-lg rounded-3xl p-4" onClick={(event) => event.stopPropagation()}>
        <div className="mb-3 flex items-center justify-between gap-2">
          <h2 className="text-base font-semibold text-slate-50">Drive footage</h2>
          <button type="button" className="min-h-11 rounded-full bg-white/10 px-3 text-sm text-slate-100" onClick={onClose}>Close</button>
        </div>
        {drive === undefined && <p className="text-sm text-slate-400">Looking for footage…</p>}
        {drive === null && <p className="text-sm text-slate-300">No footage for this trip. It may be outside the archive window.</p>}
        {drive && !src && <p className="text-sm text-slate-300">No footage for this trip. The front camera file is missing.</p>}
        {src && <video className="aspect-video w-full rounded-2xl bg-black" src={src} controls autoPlay playsInline muted />}
        {drive && (
          <Link to={`/viewer?drive=${encodeURIComponent(drive.id)}`} className="mt-3 inline-flex min-h-11 items-center rounded-full px-4 text-sm font-semibold text-white" style={{ background: "var(--color-accent)" }}>
            Open full player
          </Link>
        )}
      </div>
    </div>
  )
}
