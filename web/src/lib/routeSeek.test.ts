import assert from "node:assert/strict"
import test from "node:test"
import { footageOffset, nearestRouteIndex, segmentAt } from "./routeSeek.ts"
import { matchTripFootage } from "./tripFootage.ts"

const points = [
  { lat: 1, lon: 1, timeMs: 0 },
  { lat: 1.01, lon: 1, timeMs: 30_000 },
  { lat: 1.02, lon: 1, timeMs: 90_000 },
]

test("a tap picks the nearest route point", () => {
  assert.equal(nearestRouteIndex(points, 1.011, 1), 1)
})

test("a route time maps across a minute boundary", () => {
  const offset = footageOffset("2026-01-01T10:00:00", 90_000, "2026-01-01_10-00-00", "2026-01-01_10-02-00")
  assert.equal(offset, 90)
  assert.deepEqual(segmentAt(offset ?? 0), { index: 1, into: 30 })
})

test("a moment outside the footage has no offset", () => {
  assert.equal(footageOffset("2026-01-01T10:00:00", 600_000, "2026-01-01_10-00-00", "2026-01-01_10-01-00"), null)
})

test("trip matching still uses the shared overlap rule", () => {
  const drives = [
    { id: "late", start: "2026-01-01_11-00-00", end: "2026-01-01_11-10-00" },
    { id: "trip", start: "2026-01-01_10-00-00", end: "2026-01-01_10-05-00" },
  ]
  assert.equal(matchTripFootage(drives, "2026-01-01T10:01:00", "2026-01-01T10:04:00")?.id, "trip")
})
