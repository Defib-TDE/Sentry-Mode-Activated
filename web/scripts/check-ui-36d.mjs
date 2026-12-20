import { createServer } from "node:http"
import { mkdir, readFile, writeFile } from "node:fs/promises"
import { extname, join } from "node:path"
import pkg from "/tmp/pw/node_modules/playwright-core/index.js"
const { chromium } = pkg

const root = new URL("../dist", import.meta.url).pathname
const shots = "/opt/cursor/artifacts"
await mkdir(shots, { recursive: true })
const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".woff2": "font/woff2", ".png": "image/png" }

function api(url) {
  if (url.includes("/api/auth/check")) return { auth_required: false, authenticated: true }
  if (url.includes("/api/setup/status")) return { setup_finished: true }
  if (url.includes("/api/setup/config")) return {}
  if (url.includes("/api/system/version")) return { version: "2026.50.36d", developer_build: true }
  if (url.includes("/api/clips/drives")) {
    return { drive: { id: "2026-01-02_10-00-00", start: "2026-01-02_10-00-00", end: "2026-01-02_10-02-00", path: "/TeslaCam/RecentClips", files: ["2026-01-02/2026-01-02_10-00-00-front.mp4", "2026-01-02/2026-01-02_10-00-00-back.mp4", "2026-01-02/2026-01-02_10-01-00-front.mp4"] } }
  }
  if (url.includes("day=")) return [{ name: "RecentClips", clips: [{ date: "2026-01-01", path: "/TeslaCam/RecentClips", files: ["2026-01-01/2026-01-01_09-00-00-front.mp4"] }] }]
  if (url.includes("/api/clips?")) return [{ name: "RecentClips", hasMore: false, clips: [
    { date: "2026-01-02", path: "/TeslaCam/RecentClips", files: [], minutes: 2 },
    { date: "2026-01-01", path: "/TeslaCam/RecentClips", files: [], minutes: 1 },
  ] }]
  if (url.includes("/api/clips/telemetry")) return { frames: [], duration_sec: 0, has_gps: false, has_autopilot: false }
  if (url.includes("/api/drives/") && !url.includes("battery") && !url.includes("temperature")) {
    return { id: 1, startTime: "2026-01-02T10:00:00", endTime: "2026-01-02T10:20:00", points: [[1, 1, 0, 0], [1.01, 1, 1000, 5]], distanceMi: 1, durationMin: 20, tags: [], fsdPercent: 0, endLocation: "Town" }
  }
  if (url.includes("/api/drives")) return { drives: [{ id: 1, startTime: "2026-01-02T10:00:00", endTime: "2026-01-02T10:20:00", distanceMi: 1, durationMin: 20, tags: [] }], total: 1 }
  return {}
}

const server = createServer(async (req, res) => {
  const url = req.url ?? "/"
  if (url.startsWith("/api/")) {
    res.writeHead(200, { "content-type": "application/json", "x-sentryusb-telemetry-cache": "hit", "server-timing": "telemetry;dur=1.0" })
    res.end(JSON.stringify(api(url)))
    return
  }
  const path = url === "/" ? "/index.html" : url.split("?")[0]
  try {
    const file = await readFile(join(root, path))
    res.writeHead(200, { "content-type": types[extname(path)] ?? "application/octet-stream" })
    res.end(file)
  } catch {
    res.writeHead(200, { "content-type": "text/html" })
    res.end(await readFile(join(root, "index.html")))
  }
})
await new Promise((resolve) => server.listen(4178, resolve))
const browser = await chromium.launch({ executablePath: "/usr/local/bin/google-chrome", args: ["--no-sandbox"] })
let failed = 0

for (const size of [{ name: "phone", width: 390, height: 844 }, { name: "desktop", width: 1440, height: 900 }]) {
  const context = await browser.newContext({ viewport: size, hasTouch: size.name === "phone" })
  const page = await context.newPage()
  await page.goto("http://127.0.0.1:4178/trips/2026-01-02T10:00:00", { waitUntil: "domcontentloaded" })
  await page.waitForTimeout(600)
  const player = page.locator("[data-trip-player]")
  const before = await player.boundingBox()
  await page.waitForTimeout(400)
  const after = await player.boundingBox()
  const rear = page.getByRole("button", { name: "Rear" })
  if (await rear.count()) await rear.click()
  await page.waitForTimeout(200)
  const switched = await player.boundingBox()
  const stable = before && after && switched && Math.abs(before.height - after.height) < 2 && Math.abs(after.height - switched.height) < 2
  console.log(`${size.name} player height ${Math.round(before?.height ?? 0)} -> ${Math.round(after?.height ?? 0)} -> ${Math.round(switched?.height ?? 0)}: ${stable ? "stable" : "CHANGED"}`)
  if (!stable) failed++
  const overlap = await page.evaluate(() => {
    const box = document.querySelector("[data-trip-player]")?.getBoundingClientRect()
    if (!box) return ["player missing"]
    return [...document.querySelectorAll("body *")].flatMap((node) => {
      const style = getComputedStyle(node)
      if (style.position !== "fixed" && style.position !== "sticky") return []
      const other = node.getBoundingClientRect()
      const hit = other.width > 0 && other.height > 0 && other.left < box.right && other.right > box.left && other.top < box.bottom && other.bottom > box.top
      return hit ? [`${style.position} ${node.tagName}`] : []
    })
  })
  console.log(`${size.name} overlays on player: ${overlap.length ? overlap.join(", ") : "none"}`)
  if (overlap.length) failed++
  await page.screenshot({ path: `${shots}/36d-trip-${size.name}.png`, fullPage: true })

  await page.goto("http://127.0.0.1:4178/viewer", { waitUntil: "domcontentloaded" })
  await page.waitForTimeout(500)
  for (const name of ["Previous day", "Next day"]) {
    const button = page.getByRole("button", { name })
    const box = await button.boundingBox()
    const ok = !!box && box.width >= 43.5 && box.height >= 43.5
    console.log(`${size.name} ${name}: ${box ? `${Math.round(box.width)}x${Math.round(box.height)}` : "missing"} ${ok ? "ok" : "FAIL"}`)
    if (!ok) failed++
  }
  await page.screenshot({ path: `${shots}/36d-viewer-${size.name}.png` })

  await page.setViewportSize({ width: 844, height: 390 })
  const leave = page.getByText("Leave fullscreen", { exact: true })
  const full = page.getByRole("button", { name: "Fullscreen" })
  if (await full.count()) await full.click()
  await page.waitForTimeout(300)
  const leaveBox = await leave.boundingBox()
  const leaveOk = !!leaveBox && leaveBox.width >= 43.5 && leaveBox.height >= 43.5
  console.log(`${size.name} landscape leave: ${leaveBox ? `${Math.round(leaveBox.width)}x${Math.round(leaveBox.height)}` : "missing"} ${leaveOk ? "ok" : "FAIL"}`)
  if (!leaveOk) failed++
  await context.close()
}

const started = Date.now()
const hit = await fetch("http://127.0.0.1:4178/api/clips/telemetry?path=/TeslaCam/RecentClips&file=x.mp4")
const elapsed = Date.now() - started
console.log(`telemetry cache header ${hit.headers.get("x-sentryusb-telemetry-cache")} in ${elapsed} ms`)
if (hit.headers.get("x-sentryusb-telemetry-cache") !== "hit" || elapsed >= 300) failed++

await browser.close()
server.close()
console.log(failed ? `FAILED ${failed}` : "PASSED")
process.exit(failed ? 1 : 0)
