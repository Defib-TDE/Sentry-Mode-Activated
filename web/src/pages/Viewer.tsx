import { useCallback, useEffect, useMemo, useRef, useState } from "react"
import { OpenInNewIcon, VideocamIcon } from "@/components/icons"
import ClipPlayer from "@/components/viewer/ClipPlayer"
import ClipsPanel from "@/components/viewer/ClipsPanel"
import ViewerHttp2Banner from "@/components/viewer/ViewerHttp2Notice"
import ViewerNotice from "@/components/viewer/ViewerNotice"
import { useArchiving } from "@/hooks/useArchiving"
import type { ClipSet } from "@/hooks/useClipPlayer"
import type { ClipEntry, ClipGroup } from "@/lib/api"
import { parseClipStamp, parseDriveTime } from "@/lib/clipTime"
import { clipGroups, fetchJson } from "@/lib/fetchJson"

function parseClipStampSafe(stamp: string): number {
  return parseClipStamp(stamp) ?? Number.NaN
}

function driveClips(data: unknown): ClipEntry[] {
  const drives = data && typeof data === "object" && Array.isArray((data as { drives?: unknown }).drives)
    ? (data as { drives: { start: string; end: string; minutes: number; driving_minutes?: number; parked?: boolean; path: string; files?: string[]; distance_mi?: number | null; markers?: ClipEntry["markers"]; thumb?: string }[] }).drives
    : []
  return drives.map((drive) => ({ date: drive.start, end: drive.end, path: drive.path, files: Array.isArray(drive.files) ? drive.files : [], minutes: drive.driving_minutes ?? drive.minutes, parked: drive.parked, distanceMi: drive.distance_mi, markers: drive.markers, thumb: drive.thumb }))
}

function driveListQuery(from: string, to: string, min: number): string {
  const query = new URLSearchParams({ limit: "20" })
  if (from) query.set("from", from)
  if (to) query.set("to", to)
  if (min > 0) query.set("min_minutes", String(min))
  return query.toString()
}

const CLIPS_PAGE_SIZE = 20

// One ClipSet per minute: the minute's start time and each camera's file.
function groupByTimestamp(files: string[], basePath: string): ClipSet[] {
  const map = new Map<string, Record<string, string>>()
  for (const f of files) {
    const base = f.split("/").pop() ?? f
    const match = base.match(/^(.+)-(front|back|left_repeater|right_repeater|left_pillar|right_pillar)\.mp4$/)
    if (!match) continue
    const [, ts, cam] = match
    if (!map.has(ts)) map.set(ts, {})
    map.get(ts)![cam] = `${basePath}/${f}`
  }
  return Array.from(map.entries())
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([timestamp, cameras]) => ({ timestamp, cameras }))
}

// The clip viewer, laid out like Sentry Studio's player: the cameras fill the
// window, the clip browser floats over them and folds away, and the controls
// are one slim row.
export default function Viewer() {
  const [groups, setGroups] = useState<ClipGroup[]>([])
  const [loading, setLoading] = useState(true)
  const [loadingMore, setLoadingMore] = useState(false)
  const [category, setCategory] = useState(() => new URLSearchParams(window.location.search).get("drive") ? "Drives" : "RecentClips")
  const [selectedClip, setSelectedClip] = useState<ClipEntry | null>(null)
  const [panelOpen, setPanelOpen] = useState(true)
  const [metric, setMetric] = useState(false)
  const [driveFrom, setDriveFrom] = useState("")
  const [driveTo, setDriveTo] = useState("")
  const [driveMin, setDriveMin] = useState(0)
  const [tripIds, setTripIds] = useState<Record<string, number>>({})
  const autoOpened = useRef<string | null>(null)

  // Archiving shares the Pi's Wi-Fi with the video; warn while it runs.
  // Hiding the notice lasts until that archive finishes.
  const { archiving, etaSeconds } = useArchiving()
  const [noticeHidden, setNoticeHidden] = useState(false)
  if (!archiving && noticeHidden) setNoticeHidden(false)
  const archivingNotice = archiving && !noticeHidden ? { etaSeconds } : null
  const hideNotice = useCallback(() => setNoticeHidden(true), [])

  // Load unit from setup config (DRIVE_MAP_UNIT set in wizard)
  useEffect(() => {
    fetch("/api/setup/config")
      .then((r) => r.json())
      .then((cfg) => {
        const entry = cfg.DRIVE_MAP_UNIT
        if (entry) {
          const val = typeof entry === "object" ? (entry.active ? entry.value : null) : entry
          if (val !== null) setMetric(val === "km")
        }
      })
      .catch(() => {})
  }, [])

  // Fetch clips for the open category only. Recent days are summaries;
  // opening a day loads that day's file names.
  useEffect(() => {
    const controller = new AbortController()
    const summary = category === "RecentClips" ? "&summary=1" : ""
    const driveQuery = category === "Drives" ? driveListQuery(driveFrom, driveTo, driveMin) : ""
    const url = category === "Drives" ? `/api/clips/drives?${driveQuery}` : `/api/clips?category=${category}&limit=${CLIPS_PAGE_SIZE}${summary}`
    fetchJson<unknown>(url, { signal: controller.signal })
      .then((data) => {
        if (controller.signal.aborted) return
        const groupsNext: ClipGroup[] = category === "Drives"
          ? [{ name: "Drives", hasMore: Boolean(data && typeof data === "object" && "hasMore" in data && (data as { hasMore?: boolean }).hasMore), clips: driveClips(data) }]
          : clipGroups(data) as ClipGroup[]
        setGroups((prev) => [...prev.filter((g) => g.name !== category), ...groupsNext])
        setLoading(false)
      })
      .catch(() => { if (!controller.signal.aborted) setLoading(false) })
    return () => controller.abort()
  }, [category, driveFrom, driveTo, driveMin])

  function loadMoreClips() {
    const group = groups.find((g) => g.name === category)
    const lastClip = group?.clips[group.clips.length - 1]
    if (!group?.hasMore || !lastClip) return
    setLoadingMore(true)
    const summary = category === "RecentClips" ? "&summary=1" : ""
    const url = category === "Drives"
      ? `/api/clips/drives?${driveListQuery(driveFrom, driveTo, driveMin)}&before=${encodeURIComponent(lastClip.date)}`
      : `/api/clips?category=${category}&limit=${CLIPS_PAGE_SIZE}&before=${encodeURIComponent(lastClip.date)}${summary}`
    fetchJson<unknown>(url)
      .then((data) => {
        const listed = category === "Drives"
          ? { name: "Drives", hasMore: Boolean(data && typeof data === "object" && (data as { hasMore?: boolean }).hasMore), clips: driveClips(data) }
          : clipGroups(data).find((g) => g.name === category)
        const more = listed && Array.isArray(listed.clips) ? listed as ClipGroup : null
        if (more) {
          setGroups((prev) => prev.map((g) => (
            g.name === category ? { ...g, clips: [...g.clips, ...more.clips], hasMore: more.hasMore } : g
          )))
        }
        setLoadingMore(false)
      })
      .catch(() => setLoadingMore(false))
  }

  function changeCategory(next: string) {
    if (next !== category) setLoading(true)
    setCategory(next)
    setSelectedClip(null)
  }

  const pinnedDrive = useRef<string | null>(null)
  useEffect(() => {
    const wanted = new URLSearchParams(window.location.search).get("drive")
    if (!wanted || category !== "Drives" || loading || pinnedDrive.current === wanted) return
    const clip = groups.find((g) => g.name === "Drives")?.clips.find((item) => item.date === wanted)
    if (clip) {
      pinnedDrive.current = wanted
      void selectClip(clip)
      return
    }
    // The requested drive may be older than the first page. Ask for it directly
    // so the default latest drive cannot replace it.
    let stop = false
    fetch(`/api/clips/drives?id=${encodeURIComponent(wanted)}`)
      .then((res) => res.ok ? res.json() : null)
      .then((body: { drive?: { start: string; end: string; minutes: number; path: string; files: string[]; distance_mi?: number | null; markers?: ClipEntry["markers"]; thumb?: string } | null } | null) => {
        if (stop || !body?.drive) return
        const drive = body.drive
        pinnedDrive.current = wanted
        void selectClip({ date: drive.start, end: drive.end, path: drive.path, files: drive.files, minutes: drive.minutes, distanceMi: drive.distance_mi, markers: drive.markers, thumb: drive.thumb })
      })
      .catch(() => {})
    return () => { stop = true }
  }, [category, loading, groups])

  useEffect(() => {
    if (loading || selectedClip || autoOpened.current) return
    if (new URLSearchParams(window.location.search).get("drive")) return
    const first = groups.find((g) => g.name === category)?.clips[0]
    if (!first) return
    autoOpened.current = category
    void selectClip(first)
  })

  async function selectClip(clip: ClipEntry) {
    let chosen = clip
    if (category === "RecentClips" && clip.files.length === 0) {
      try {
        const data = await fetchJson<unknown>(`/api/clips?category=RecentClips&day=${encodeURIComponent(clip.date)}`)
        const full = (clipGroups(data).find((g) => g.name === "RecentClips")?.clips[0] ?? null) as ClipEntry | null
        if (full?.files?.length) {
          chosen = { ...clip, files: full.files }
          setGroups((prev) => prev.map((g) => (
            g.name === category
              ? { ...g, clips: g.clips.map((c) => c.date === clip.date ? { ...c, files: full.files } : c) }
              : g
          )))
        }
      } catch { /* the empty player explains that the files did not load */ }
    }
    setSelectedClip(chosen)
    // On a phone the open panel covers the cameras; get it out of the way.
    if (window.innerWidth < 768) setPanelOpen(false)
  }

  async function deleteClip(clip: ClipEntry) {
    try {
      // Delete via /mutable/TeslaCam (the snapshot-symlink tree this view
      // actually lists from), NOT /mnt/cam. /mnt/cam is the live cam-disk
      // image, which is unmounted on the Pi side whenever the USB gadget is
      // presenting it to the car — so the old path silently no-op'd in
      // normal operation while the row vanished optimistically here. The
      // backend's delete handler also runs its SavedClips/SentryClips
      // snapshot-symlink cleanup off this exact path. Matches the download
      // button below and the Files page.
      const fullPath = `/mutable/TeslaCam/${category}/${clip.date}`
      await fetch(`/api/files?path=${encodeURIComponent(fullPath)}`, { method: "DELETE" })
      setGroups((prev) => prev.map((g) => (
        g.name === category ? { ...g, clips: g.clips.filter((c) => c.date !== clip.date) } : g
      )))
      if (selectedClip?.date === clip.date) setSelectedClip(null)
    } catch { /* ignore */ }
  }

  function postZip(paths: string[]) {
    if (paths.length === 0) return
    const form = document.createElement("form")
    form.method = "POST"
    form.action = "/api/files/download-zip-multi"
    form.target = "_blank"
    const input = document.createElement("input")
    input.type = "hidden"
    input.name = "paths"
    input.value = JSON.stringify(paths)
    form.append(input)
    document.body.append(form)
    form.submit()
    form.remove()
  }

  function recentFiles(stamp: string, hour: boolean): string[] {
    if (!selectedClip || stamp.length < 13) return []
    const prefix = hour ? stamp.slice(0, 13) : stamp
    return selectedClip.files
      .filter((name) => name.startsWith(`${prefix}-`) || name.startsWith(prefix))
      .map((name) => `/mutable/TeslaCam/${category}/${selectedClip.date}/${name}`)
  }

  // Saved and Sentry events are one folder. Recent days are huge, so the
  // download is the minute on screen or that hour.
  const downloadFolder = selectedClip && category !== "RecentClips"
    ? () => {
        const fullPath = `/mutable/TeslaCam/${category}/${selectedClip.date}`
        window.open(`/api/files/download-zip?path=${encodeURIComponent(fullPath)}`, "_blank")
      }
    : undefined
  const downloadMinute = selectedClip && category === "RecentClips"
    ? (stamp: string) => postZip(recentFiles(stamp, false))
    : undefined
  const downloadHour = selectedClip && category === "RecentClips"
    ? (stamp: string) => postZip(recentFiles(stamp, true))
    : undefined

  // Pressing play folds the clip browser away so nothing covers the cameras;
  // the Clips button brings it back.
  const foldPanel = useCallback(() => setPanelOpen(false), [])

  const clipSets = useMemo(
    () => (selectedClip ? groupByTimestamp(selectedClip.files, selectedClip.path) : []),
    [selectedClip],
  )

  useEffect(() => {
    if (category !== "Drives") return
    fetch("/api/drives?limit=100")
      .then((res) => res.ok ? res.json() : null)
      .then((body: { drives?: { id: number; startTime: string; endTime: string }[] } | null) => {
        const drives = groups.find((group) => group.name === "Drives")?.clips ?? []
        const next: Record<string, number> = {}
        for (const clip of drives) {
          const from = parseClipStampSafe(clip.date)
          const match = (Array.isArray(body?.drives) ? body.drives : []).find((drive) => {
            const start = parseDriveTime(drive.startTime) ?? Number.NaN
            const end = parseDriveTime(drive.endTime) ?? Number.NaN
            return Number.isFinite(from) && Number.isFinite(start) && from <= end && from + (clip.minutes ?? 1) * 60_000 >= start
          })
          if (match) next[clip.date] = match.id
        }
        setTripIds(next)
      })
      .catch(() => {})
  }, [category, groups])

  const shownGroups = useMemo(() => {
    if (category !== "Drives") return groups
    return groups.map((group) => group.name !== "Drives" ? group : {
      ...group,
      clips: group.clips.filter((clip) => {
        const day = clip.date.slice(0, 10)
        if (driveFrom && day < driveFrom) return false
        if (driveTo && day > driveTo) return false
        if (driveMin > 0 && (clip.minutes ?? 0) < driveMin) return false
        return true
      }).map((clip) => ({ ...clip, tripId: tripIds[clip.date] })),
    })
  }, [category, groups, driveFrom, driveTo, driveMin, tripIds])

  const driveList = shownGroups.find((group) => group.name === "Drives")?.clips ?? []
  const driveIndex = selectedClip ? driveList.findIndex((clip) => clip.date === selectedClip.date) : -1

  const panel = (
    <ClipsPanel
      open={panelOpen}
      onOpenChange={setPanelOpen}
      groups={shownGroups}
      category={category}
      driveFrom={driveFrom}
      driveTo={driveTo}
      driveMin={driveMin}
      onDriveFilter={(next) => { setDriveFrom(next.from); setDriveTo(next.to); setDriveMin(next.min) }}
      onCategory={changeCategory}
      loading={loading}
      loadingMore={loadingMore}
      onLoadMore={loadMoreClips}
      selected={selectedClip}
      onSelect={selectClip}
      onDelete={deleteClip}
    />
  )

  const recentDays = (groups.find((group) => group.name === "RecentClips")?.clips ?? []).map((clip) => clip.date).filter((day) => /^\d{4}-\d{2}-\d{2}$/.test(day))
  const selectedDay = selectedClip?.date.slice(0, 10) ?? new URLSearchParams(window.location.search).get("day") ?? recentDays[0] ?? ""
  const dayIndex = recentDays.indexOf(selectedDay)

  async function openDay(day: string) {
    if (!recentDays.includes(day)) return
    setCategory("RecentClips")
    setSelectedClip(null)
    const url = new URL(window.location.href)
    url.searchParams.set("day", day)
    url.searchParams.delete("drive")
    window.history.pushState({}, "", url)
    let data: unknown
    try {
      data = await fetchJson<unknown>(`/api/clips?category=RecentClips&day=${encodeURIComponent(day)}`)
    } catch {
      return
    }
    const full = (clipGroups(data).find((group) => group.name === "RecentClips")?.clips[0] ?? null) as ClipEntry | null
    if (!full) return
    setGroups((prev) => prev.map((group) => group.name !== "RecentClips" ? group : {
      ...group,
      clips: group.clips.map((clip) => clip.date === day ? { ...clip, files: Array.isArray(full.files) ? full.files : [], path: full.path } : clip),
    }))
    setSelectedClip({ ...full, date: day, files: Array.isArray(full.files) ? full.files : [] })
    if (window.innerWidth < 768) setPanelOpen(false)
  }

  useEffect(() => {
    const onPop = () => {
      const day = new URLSearchParams(window.location.search).get("day")
      if (day) void openDay(day)
    }
    window.addEventListener("popstate", onPop)
    return () => window.removeEventListener("popstate", onPop)
  })

  useEffect(() => {
    const day = new URLSearchParams(window.location.search).get("day")
    if (!day || loading || category !== "RecentClips") return
    if (selectedClip?.date === day && selectedClip.files.length > 0) return
    void openDay(day)
  }, [loading, category])

  const dayLabel = selectedDay ? new Date(`${selectedDay}T12:00:00`).toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" }) : ""

  return (
    <div className="min-h-[320px] flex-1 pb-2 md:pb-3">
      <h1 className="sr-only">Viewer</h1>
      <ViewerHttp2Banner />
      {category === "RecentClips" && recentDays.length > 0 && (
        <div className="mb-2 flex items-center gap-2">
          <button type="button" aria-label="Previous day" disabled={dayIndex < 0 || dayIndex >= recentDays.length - 1} className="min-h-11 min-w-11 rounded-full bg-white/10 px-3 text-sm disabled:opacity-40" onClick={() => void openDay(recentDays[dayIndex + 1])}>Previous day</button>
          <p className="min-w-0 flex-1 text-center text-sm font-semibold text-slate-100">{dayLabel}</p>
          <button type="button" aria-label="Next day" disabled={dayIndex <= 0} className="min-h-11 min-w-11 rounded-full bg-white/10 px-3 text-sm disabled:opacity-40" onClick={() => void openDay(recentDays[dayIndex - 1])}>Next day</button>
          <input aria-label="Footage day" type="date" min={recentDays[recentDays.length - 1]} max={recentDays[0]} value={selectedDay} className="min-h-11 rounded-md bg-white/10 px-2 text-sm text-slate-100" onChange={(event) => {
            const wanted = event.target.value
            const day = recentDays.includes(wanted) ? wanted : recentDays.find((item) => item <= wanted) ?? recentDays[recentDays.length - 1]
            if (day) void openDay(day)
          }} />
        </div>
      )}
      {selectedClip && clipSets.length > 0 ? (
        <ClipPlayer
          key={`${selectedClip.path}:${selectedClip.date}`}
          clip={selectedClip}
          clipSets={clipSets}
          metric={metric}
          onDownload={downloadFolder}
          onDownloadMinute={downloadMinute}
          onDownloadHour={downloadHour}
          panel={panel}
          onPlay={foldPanel}
          archiving={archivingNotice}
          onDismissArchiving={hideNotice}
          onPrevDrive={category === "Drives" && driveIndex >= 0 && driveIndex < driveList.length - 1 ? () => void selectClip(driveList[driveIndex + 1]) : undefined}
          onNextDrive={category === "Drives" && driveIndex > 0 ? () => void selectClip(driveList[driveIndex - 1]) : undefined}
          startAtBeginning={category === "Drives"}
        />
      ) : (
        <div className="relative flex h-full items-center justify-center overflow-hidden rounded-lg bg-black/40">
          <div className={"max-w-xs px-4 text-center" + (panelOpen ? " max-md:hidden" : "")}>
            <VideocamIcon className="mx-auto mb-3 h-14 w-14 text-slate-600" />
            <p className="text-sm font-medium text-slate-300">
              {selectedClip ? "No video files found" : "Pick a clip to watch"}
            </p>
            <p className="mt-1 text-xs text-slate-500">
              Every camera plays together, in sync. Space plays and pauses, the arrow keys skip, F is fullscreen.
            </p>
            <a
              href="https://github.com/ChadR23/Sentry-Six"
              target="_blank"
              rel="noopener noreferrer"
              className="mt-4 inline-flex min-h-11 items-center gap-1 text-[11px] font-medium text-blue-400 transition-colors hover:text-blue-300"
            >
              For exporting and sharing clips, try Sentry Studio <OpenInNewIcon className="h-2.5 w-2.5" />
            </a>
          </div>
          {panel}
          <ViewerNotice
            archiving={archivingNotice}
            onDismiss={hideNotice}
            className="absolute bottom-2 left-2 right-2 mx-auto max-w-xl"
          />
        </div>
      )}
    </div>
  )
}
