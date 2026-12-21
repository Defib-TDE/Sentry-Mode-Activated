import { useEffect, useMemo, useRef, useState } from "react"
import { Link } from "react-router-dom"
import { matchTripFootage } from "@/lib/tripFootage"
import { footageOffset, segmentAt } from "@/lib/routeSeek"
import { fetchJson } from "@/lib/fetchJson"

interface DriveClip {
  id: string
  start: string
  end: string
  path: string
  files: string[]
}

const CAMERAS = ["front", "back", "left_repeater", "right_repeater", "left_pillar", "right_pillar"] as const
const LABEL: Record<string, string> = {
  front: "Front",
  back: "Rear",
  left_repeater: "Left repeater",
  right_repeater: "Right repeater",
  left_pillar: "Left pillar",
  right_pillar: "Right pillar",
}

/** Inline trip player. One video, reserved 16:9 space, cameras swap the source. */
export function TripPlayer({ startTime, endTime, seekPointMs, onTime, onClose }: {
  startTime: string
  endTime: string
  seekPointMs?: number | null
  onTime?: (seconds: number) => void
  onClose?: () => void
}) {
  const [drive, setDrive] = useState<DriveClip | null | undefined>(undefined)
  const [segment, setSegment] = useState(0)
  const [camera, setCamera] = useState<(typeof CAMERAS)[number]>("front")
  const [note, setNote] = useState<string | null>(null)
  const pendingSeek = useRef<number | null>(null)
  const videoRef = useRef<HTMLVideoElement>(null)
  const rootRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    let stop = false
    const query = new URLSearchParams({ match_start: startTime, match_end: endTime })
    fetchJson<{ drive?: DriveClip | null } | null>(`/api/clips/drives?${query}`)
      .then((body: { drive?: DriveClip | null } | null) => {
        if (stop) return
        const match = body?.drive ? matchTripFootage([body.drive], startTime, endTime) : null
        setDrive(match)
      })
      .catch(() => { if (!stop) setDrive(null) })
    return () => { stop = true }
  }, [startTime, endTime])

  const stamps = useMemo(() => {
    const names = (drive?.files ?? []).map((file) => file.split("/").pop() ?? file)
    return [...new Set(names.map((name) => name.replace(/-(front|back|left_repeater|right_repeater|left_pillar|right_pillar)\.mp4$/, "")).filter((name) => name !== ""))].sort()
  }, [drive])
  const stamp = stamps[segment] ?? ""
  const file = drive?.files.find((name) => name.endsWith(`${stamp}-${camera}.mp4`))
  const src = drive && file ? `${drive.path}/${file}` : null

  useEffect(() => {
    if (seekPointMs == null || !drive) return
    if (seekPointMs < 0) {
      setNote("No footage for that moment.")
      return
    }
    const offset = footageOffset(startTime, seekPointMs, drive.start, drive.end)
    if (offset === null) {
      setNote("No footage for that moment.")
      return
    }
    const next = segmentAt(offset)
    if (next.index >= stamps.length) {
      setNote("No footage for that moment.")
      return
    }
    setNote(null)
    pendingSeek.current = next.into
    setSegment(next.index)
    const video = videoRef.current
    if (video && video.readyState >= 1) {
      video.currentTime = next.into
      pendingSeek.current = null
    }
  }, [seekPointMs, drive, stamps.length, startTime])

  function enterFullscreen() {
    const video = videoRef.current as (HTMLVideoElement & { webkitEnterFullscreen?: () => void }) | null
    if (rootRef.current?.requestFullscreen) void rootRef.current.requestFullscreen()
    else video?.webkitEnterFullscreen?.()
  }

  return (
    <div ref={rootRef} data-trip-player="" className="w-full min-w-0 max-w-full overflow-hidden rounded-2xl border border-slate-700 bg-slate-950 p-3 text-slate-100">
      <div className="mb-2 flex min-h-11 items-center justify-between gap-2">
        <h2 className="text-base font-semibold">Trip footage</h2>
        <div className="flex gap-2">
          <button type="button" disabled={!src} className="min-h-11 rounded-full bg-white/10 px-3 text-sm disabled:opacity-40" onClick={enterFullscreen}>Fullscreen</button>
          {onClose && <button type="button" className="min-h-11 rounded-full bg-white/10 px-3 text-sm" onClick={onClose}>Close</button>}
        </div>
      </div>
      <div className="relative aspect-video w-full overflow-hidden rounded-xl bg-black">
        {drive === undefined && <p className="absolute inset-0 flex items-center justify-center text-sm text-slate-300">Looking for footage…</p>}
        {drive === null && <p className="absolute inset-0 flex items-center justify-center px-4 text-center text-sm text-slate-200">No footage for this trip.</p>}
        {note && <p className="absolute inset-x-0 top-2 z-10 px-3 text-center text-sm text-amber-200">{note}</p>}
        {drive && !src && !note && <p className="absolute inset-0 flex items-center justify-center text-sm text-slate-200">{LABEL[camera]} footage is missing.</p>}
        {src && (
          <video
            ref={videoRef}
            className="h-full w-full object-contain"
            src={src}
            controls
            playsInline
            muted
            onLoadedMetadata={(event) => {
              if (pendingSeek.current == null) return
              event.currentTarget.currentTime = pendingSeek.current
              pendingSeek.current = null
            }}
            onTimeUpdate={(event) => onTime?.(segment * 60 + event.currentTarget.currentTime)}
            onEnded={() => { if (segment + 1 < stamps.length) setSegment(segment + 1) }}
          />
        )}
      </div>
      <div className="mt-2 flex h-11 min-w-0 max-w-full gap-2 overflow-x-auto">
        {CAMERAS.map((cam) => (
          <button key={cam} type="button" disabled={!drive} aria-pressed={camera === cam} className={`min-h-11 shrink-0 rounded-full px-3 text-xs disabled:opacity-40 ${camera === cam ? "bg-blue-500/30 text-blue-100" : "bg-white/10"}`} onClick={() => setCamera(cam)}>
            {LABEL[cam]}
          </button>
        ))}
      </div>
      <div className="mt-2 h-11">
        {drive ? (
          <Link to={`/viewer?drive=${encodeURIComponent(drive.id)}`} className="inline-flex min-h-11 items-center rounded-full px-4 text-sm font-semibold text-white" style={{ background: "var(--color-accent)" }}>
            See all cameras
          </Link>
        ) : (
          <span className="inline-flex min-h-11 items-center rounded-full bg-white/10 px-4 text-sm text-slate-400">See all cameras</span>
        )}
      </div>
    </div>
  )
}
