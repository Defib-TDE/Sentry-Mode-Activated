import { useEffect, useMemo, useRef, useState } from "react"
import { Link } from "react-router-dom"
import { matchTripFootage } from "@/lib/tripFootage"
import { footageOffset, segmentAt } from "@/lib/routeSeek"

interface DriveClip {
  id: string
  start: string
  end: string
  path: string
  files: string[]
}

const CAMERAS = ["back", "left_repeater", "right_repeater", "left_pillar", "right_pillar"] as const
const LABEL: Record<string, string> = {
  back: "Rear",
  left_repeater: "Left repeater",
  right_repeater: "Right repeater",
  left_pillar: "Left pillar",
  right_pillar: "Right pillar",
}

/** Front-camera player for one trip. Other cameras load only when opened. */
export function TripPlayer({ startTime, endTime, onClose, seekPointMs, onTime }: {
  startTime: string
  endTime: string
  onClose: () => void
  seekPointMs?: number | null
  onTime?: (seconds: number) => void
}) {
  const [drive, setDrive] = useState<DriveClip | null | undefined>(undefined)
  const [segment, setSegment] = useState(0)
  const [extra, setExtra] = useState<string[]>([])
  const [note, setNote] = useState<string | null>(null)
  const videoRef = useRef<HTMLVideoElement>(null)

  useEffect(() => {
    let stop = false
    const query = new URLSearchParams({ match_start: startTime, match_end: endTime })
    fetch(`/api/clips/drives?${query}`)
      .then((res) => res.ok ? res.json() : null)
      .then((body: { drive?: DriveClip | null } | null) => {
        if (stop) return
        const match = body?.drive ? matchTripFootage([body.drive], startTime, endTime) : null
        setDrive(match)
      })
      .catch(() => { if (!stop) setDrive(null) })
    return () => { stop = true }
  }, [startTime, endTime])

  const fronts = useMemo(() => (drive?.files ?? []).filter((file) => file.endsWith("-front.mp4")).sort(), [drive])
  const stamp = fronts[segment]?.split("/").pop()?.replace(/-front\.mp4$/, "") ?? ""
  const src = drive && fronts[segment] ? `${drive.path}/${fronts[segment]}` : null

  useEffect(() => {
    if (seekPointMs == null || !drive) return
    const offset = footageOffset(startTime, seekPointMs, drive.start, drive.end)
    if (offset === null) {
      setNote("No footage for that moment.")
      return
    }
    const next = segmentAt(offset)
    if (next.index >= fronts.length) {
      setNote("No footage for that moment.")
      return
    }
    setNote(null)
    setSegment(next.index)
    const video = videoRef.current
    if (video) video.currentTime = next.into
  }, [seekPointMs, drive, fronts.length, startTime])

  return (
    <div className="fixed inset-0 z-[800] flex items-end justify-center bg-black/60 p-3 sm:items-center" role="presentation" onClick={onClose}>
      <div role="dialog" aria-modal="true" aria-label="Trip footage" className="glass-card w-full max-w-lg rounded-3xl p-4 sm:max-w-2xl" onClick={(event) => event.stopPropagation()}>
        <div className="mb-3 flex items-center justify-between gap-2">
          <h2 className="text-base font-semibold text-slate-50">Trip footage</h2>
          <button type="button" className="min-h-11 rounded-full bg-white/10 px-3 text-sm text-slate-100" onClick={onClose}>Close</button>
        </div>
        {drive === undefined && <p className="text-sm text-slate-400">Looking for footage…</p>}
        {drive === null && <p className="text-sm text-slate-300">No footage for this trip. It may be outside the archive window.</p>}
        {note && <p className="mb-2 text-sm text-amber-200">{note}</p>}
        {src && (
          <video
            ref={videoRef}
            className="aspect-video w-full rounded-2xl bg-black"
            src={src}
            controls
            autoPlay
            playsInline
            muted
            onTimeUpdate={(event) => onTime?.(segment * 60 + event.currentTarget.currentTime)}
            onEnded={() => { if (segment + 1 < fronts.length) setSegment(segment + 1) }}
          />
        )}
        {src && <p className="mt-2 text-xs text-slate-400">Front camera</p>}
        {drive && src && (
          <div className="mt-2 flex flex-wrap gap-2">
            {CAMERAS.map((cam) => {
              const on = extra.includes(cam)
              return (
                <button key={cam} type="button" aria-pressed={on} className="min-h-11 rounded-full bg-white/10 px-3 text-xs text-slate-100" onClick={() => setExtra((prev) => on ? prev.filter((item) => item !== cam) : [...prev, cam])}>
                  {LABEL[cam]}
                </button>
              )
            })}
          </div>
        )}
        {drive && extra.length > 0 && stamp && (
          <div className="mt-2 grid grid-cols-2 gap-2">
            {extra.map((cam) => {
              const file = drive.files.find((name) => name.endsWith(`${stamp}-${cam}.mp4`))
              return file
                ? <video key={cam} className="aspect-video w-full rounded-xl bg-black" src={`${drive.path}/${file}`} muted playsInline autoPlay />
                : <p key={cam} className="rounded-xl bg-white/5 p-3 text-xs text-slate-300">{LABEL[cam]} footage is missing.</p>
            })}
          </div>
        )}
        {drive && (
          <Link to={`/viewer?drive=${encodeURIComponent(drive.id)}`} className="mt-3 inline-flex min-h-11 items-center rounded-full px-4 text-sm font-semibold text-white" style={{ background: "var(--color-accent)" }}>
            See all cameras
          </Link>
        )}
      </div>
    </div>
  )
}
