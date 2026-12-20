import { createServer } from "node:http"
import { readFile } from "node:fs/promises"
import { extname, join } from "node:path"
import pkg from "/tmp/pw/node_modules/playwright-core/index.js"
const { chromium } = pkg

const root = new URL("../dist", import.meta.url).pathname
const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".woff2": "font/woff2", ".png": "image/png", ".webmanifest": "application/manifest+json" }

const clip = {
  date: "2026-01-02_10-00-00",
  path: "/TeslaCam/RecentClips",
  files: ["2026-01-02/2026-01-02_10-00-00-front.mp4", "2026-01-02/2026-01-02_10-00-00-back.mp4"],
}

function api(url) {
  if (url.includes("/api/auth/check")) return { auth_required: false, authenticated: true }
  if (url.includes("/api/setup/status")) return { setup_finished: true }
  if (url.includes("/api/setup/config")) return {}
  if (url.includes("/api/system/version")) return { version: "2026.50.35d", developer_build: true }
  if (url.includes("/api/clips/drives")) return { drives: [{ id: clip.date, start: clip.date, end: clip.date, minutes: 2, path: clip.path, files: clip.files }], hasMore: true }
  if (url.includes("/api/clips?")) return [{ name: "RecentClips", clips: [clip], hasMore: true }]
  if (url.includes("/api/clips/telemetry")) return { frames: [], duration_sec: 0, has_gps: false, has_autopilot: false }
  if (url.includes("/api/drives/stats")) return { drives_count: 1, processed_count: 1 }
  if (url.includes("/api/drives/") && !url.includes("battery") && !url.includes("temperature")) {
    return { id: 1, startTime: "2026-01-02T10:00:00", endTime: "2026-01-02T10:20:00", points: [[1, 1, 0, 0], [1.01, 1, 1000, 5]], distanceMi: 1, durationMin: 20, tags: [], fsdPercent: 0 }
  }
  if (url.includes("/api/drives")) return { drives: [{ id: 1, startTime: "2026-01-02T10:00:00", endTime: "2026-01-02T10:20:00", distanceMi: 1, durationMin: 20, tags: [] }], total: 1 }
  if (url.includes("/api/charging")) return { sessions: [] }
  return {}
}

const server = createServer(async (req, res) => {
  const url = req.url ?? "/"
  if (url.startsWith("/api/")) {
    const body = JSON.stringify(api(url))
    res.writeHead(200, {
      "content-type": "application/json",
      "x-sentryusb-telemetry-cache": url.includes("telemetry") ? "hit" : "miss",
      "server-timing": "telemetry;dur=1.0",
    })
    res.end(body)
    return
  }
  const path = url === "/" ? "/index.html" : url.split("?")[0]
  try {
    const file = await readFile(join(root, path))
    res.writeHead(200, { "content-type": types[extname(path)] ?? "application/octet-stream" })
    res.end(file)
  } catch {
    const file = await readFile(join(root, "index.html"))
    res.writeHead(200, { "content-type": "text/html" })
    res.end(file)
  }
})

await new Promise((resolve) => server.listen(4177, resolve))
const browser = await chromium.launch({ executablePath: "/usr/local/bin/google-chrome", args: ["--no-sandbox"] })

const pages = ["/viewer", "/trips", "/trips/2026-01-02T10:00:00", "/charging", "/safety", "/fsd"]
const sizes = [{ name: "desktop", width: 1440, height: 900 }, { name: "phone", width: 390, height: 844 }]
let failed = 0

for (const size of sizes) {
  const context = await browser.newContext({ viewport: size, hasTouch: size.name === "phone" })
  const page = await context.newPage()
  for (const path of pages) {
    await page.goto(`http://127.0.0.1:4177${path}`, { waitUntil: "domcontentloaded" })
    await page.waitForTimeout(400)
    const small = await page.evaluate(() => {
      const nodes = [...document.querySelectorAll("button, a, [role='button'], [role='slider'], input, select")]
      return nodes.flatMap((node) => {
        const style = getComputedStyle(node)
        const box = node.getBoundingClientRect()
        if (style.display === "none" || style.visibility === "hidden" || box.width === 0 || box.height === 0) return []
        if (box.width + 0.5 >= 44 && box.height + 0.5 >= 44) return []
        const label = node.getAttribute("aria-label") || node.textContent?.trim().slice(0, 40) || node.tagName
        return [`${label} ${Math.round(box.width)}x${Math.round(box.height)}`]
      })
    })
    if (small.length) {
      failed += small.length
      console.log(`${size.name} ${path}: ${small.length} under 44px`)
      for (const item of small.slice(0, 30)) console.log(`  ${item}`)
    } else {
      console.log(`${size.name} ${path}: all visible controls are at least 44px`)
    }
  }

  await page.goto("http://127.0.0.1:4177/viewer", { waitUntil: "domcontentloaded" })
  const clipButton = page.getByRole("button", { name: /10:00|Jan/ }).first()
  if (await clipButton.count()) await clipButton.click()
  await page.waitForTimeout(500)
  const full = page.getByRole("button", { name: "Fullscreen" })
  if (await full.count()) {
    await full.click()
    await page.waitForTimeout(400)
    const measured = await page.evaluate(() => {
      const video = document.querySelector("video[data-shown='true']")
      const box = video?.getBoundingClientRect()
      return { vw: window.innerWidth, vh: window.innerHeight, w: box?.width ?? 0, h: box?.height ?? 0, videos: document.querySelectorAll("video[data-shown='true']").length }
    })
    const fills = measured.w >= measured.vw * 0.9 || measured.h >= measured.vh * 0.9
    console.log(`${size.name} fullscreen video ${Math.round(measured.w)}x${Math.round(measured.h)} in ${measured.vw}x${measured.vh}, shown cameras ${measured.videos}: ${fills ? "fills" : "TOO SMALL"}`)
    if (!fills) failed += 1
  } else {
    console.log(`${size.name} fullscreen: Fullscreen button missing`)
    failed += 1
  }
  await context.close()
}

await browser.close()
server.close()
if (failed) {
  console.log(`FAILED ${failed}`)
  process.exit(1)
}
console.log("PASSED")
