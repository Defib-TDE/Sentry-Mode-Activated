import { createServer } from "node:http"
import { readFile } from "node:fs/promises"
import { extname, join } from "node:path"
import pkg from "/tmp/pw/node_modules/playwright-core/index.js"
const { chromium } = pkg

const root = new URL("../dist", import.meta.url).pathname
const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".woff2": "font/woff2", ".png": "image/png" }

function api(url) {
  if (url.includes("/api/auth/check")) return { auth_required: false, authenticated: true }
  if (url.includes("/api/setup/status")) return { setup_finished: true }
  if (url.includes("/api/setup/config")) return {}
  if (url.includes("/api/system/version")) return { version: "2026.50.37d", developer_build: true }
  if (url.includes("/api/clips/drives")) {
    return { drive: { id: "2026-01-02_10-00-00", start: "2026-01-02_10-00-00", end: "2026-01-02_10-02-00", path: "/TeslaCam/RecentClips", files: ["2026-01-02/2026-01-02_10-00-00-front.mp4", "2026-01-02/2026-01-02_10-00-00-back.mp4", "2026-01-02/2026-01-02_10-00-00-right_pillar.mp4"] } }
  }
  if (url.includes("/api/clips/telemetry")) return { frames: [{ t: 0, speed: 0 }], duration_sec: 1, has_gps: false, has_autopilot: false }
  if (url.includes("/api/clips?")) return [{ name: "RecentClips", clips: [
    { date: "2026-01-02", path: "/TeslaCam/RecentClips", files: ["2026-01-02/2026-01-02_10-00-00-front.mp4"] },
    { date: "2026-01-01", path: "/TeslaCam/RecentClips", files: ["2026-01-01/2026-01-01_09-00-00-front.mp4"] },
  ] }]
  if (url.includes("/api/drives/") && !url.includes("battery") && !url.includes("temperature")) {
    return { id: 1, startTime: "2026-01-02T10:00:00", endTime: "2026-01-02T10:20:00", points: [[1, 1, 0, 0], [1.01, 1, 1000, 5]], distanceMi: 1, durationMin: 20, tags: [], fsdPercent: 0, endLocation: "Town" }
  }
  if (url.includes("/api/drives")) return [{ id: 1, startTime: "2026-01-02T10:00:00", endTime: "2026-01-02T10:20:00", distanceMi: 1, distanceKm: 1.6, durationMs: 1200000, tags: [] }]
  return {}
}

const server = createServer(async (req, res) => {
  const url = req.url ?? "/"
  if (url.startsWith("/api/")) {
    if (url.includes("match_start")) await new Promise((resolve) => setTimeout(resolve, 350))
    if (url.includes("telemetry")) await new Promise((resolve) => setTimeout(resolve, 20))
    res.writeHead(200, { "content-type": "application/json", "x-sentryusb-telemetry-cache": "hit", "server-timing": "telemetry;dur=0.2" })
    res.end(JSON.stringify(api(url)))
    return
  }
  const path = url === "/" ? "/index.html" : url.split("?")[0]
  try {
    const file = await readFile(join(root, path))
    res.writeHead(200, { "content-type": types[extname(path)] ?? "application/octet-stream" })
    res.end(file)
  } catch {
    if (path.endsWith(".mp4")) {
      await new Promise((resolve) => setTimeout(resolve, 600))
      res.writeHead(200, { "content-type": "video/mp4" })
      res.end(await readFile("/tmp/clip.mp4"))
      return
    }
    res.writeHead(200, { "content-type": "text/html" })
    res.end(await readFile(join(root, "index.html")))
  }
})
await new Promise((resolve) => server.listen(4179, resolve))
const browser = await chromium.launch({ executablePath: "/usr/local/bin/google-chrome", args: ["--no-sandbox"] })
let failed = 0

async function measure(page, label) {
  const player = page.locator("[data-trip-player]").first()
  await player.waitFor()
  const loading = await player.boundingBox()
  await page.waitForTimeout(500)
  const loaded = await player.boundingBox()
  const pillar = page.getByRole("button", { name: "Right pillar" }).first()
  if (await pillar.count()) await pillar.click()
  await page.waitForTimeout(200)
  const switched = await player.boundingBox()
  const same = loading && loaded && switched
    && Math.abs(loading.width - loaded.width) < 1 && Math.abs(loading.height - loaded.height) < 1
    && Math.abs(loaded.width - switched.width) < 1 && Math.abs(loaded.height - switched.height) < 1
  console.log(`${label} player ${Math.round(loading?.width ?? 0)}x${Math.round(loading?.height ?? 0)} -> ${Math.round(loaded?.width ?? 0)}x${Math.round(loaded?.height ?? 0)} -> ${Math.round(switched?.width ?? 0)}x${Math.round(switched?.height ?? 0)}: ${same ? "identical" : "CHANGED"}`)
  if (!same) failed++
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)
  console.log(`${label} horizontal overflow ${overflow}px`)
  if (overflow > 1) failed++
  const full = await page.getByRole("button", { name: "Fullscreen" }).first().boundingBox()
  const width = page.viewportSize()?.width ?? 0
  const clipped = !full || full.x < 0 || full.x + full.width > width + 1
  console.log(`${label} fullscreen ${full ? `${Math.round(full.x)}-${Math.round(full.x + full.width)}` : "missing"} of ${width}: ${clipped ? "CLIPPED" : "visible"}`)
  if (clipped) failed++
}

for (const size of [{ name: "phone-390", width: 390, height: 844 }, { name: "phone-360", width: 360, height: 800 }, { name: "desktop", width: 1440, height: 900 }]) {
  const context = await browser.newContext({ viewport: size })
  const page = await context.newPage()
  await page.goto("http://127.0.0.1:4179/trips/2026-01-02T10:00:00", { waitUntil: "domcontentloaded" })
  await measure(page, `${size.name} trip detail`)
  await page.goto("http://127.0.0.1:4179/trips?range=all", { waitUntil: "domcontentloaded" })
  await page.waitForTimeout(400)
  const play = page.getByRole("button", { name: "Play footage" }).first()
  if (await play.count()) {
    await play.click()
    await measure(page, `${size.name} trips list`)
  } else {
    console.log(`${size.name} trips list: Play footage missing`)
    failed++
  }
  await context.close()
}

const context = await browser.newContext({ viewport: { width: 1440, height: 900 } })
const page = await context.newPage()
await page.goto("http://127.0.0.1:4179/viewer", { waitUntil: "domcontentloaded" })
await page.waitForResponse((res) => res.url().includes("/api/clips/telemetry"))
await page.waitForTimeout(800)
const second = page.waitForResponse((res) => res.url().includes("/api/clips/telemetry") && res.url().includes("2026-01-01"))
const started = Date.now()
await page.locator("button[aria-current]").locator("xpath=ancestor::div[contains(@class,'group')]").locator("xpath=following-sibling::div//button").first().click()
await second
const elapsed = Date.now() - started
const timing = await page.evaluate(() => {
  const entry = performance.getEntriesByType("resource").filter((item) => item.name.includes("/api/clips/telemetry")).at(-1)
  return entry ? Math.round(entry.duration) : -1
})
console.log(`telemetry cache-hit open ${elapsed} ms, request ${timing} ms`)
if (elapsed >= 150) failed++
await context.close()

await browser.close()
server.close()
console.log(failed ? `FAILED ${failed}` : "PASSED")
process.exit(failed ? 1 : 0)
