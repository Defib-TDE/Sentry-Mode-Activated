import assert from "node:assert/strict"
import test from "node:test"
import { matchTripFootage } from "./tripFootage.ts"

const drives = [
  { id: "2026-12-19_20-52-22", start: "2026-12-19_20-52-22", end: "2026-12-19_21-05-00" },
  { id: "2026-12-19_19-49-55", start: "2026-12-19_19-49-55", end: "2026-12-19_20-20-00" },
]

test("an evening trip matches the drive it overlaps, not the newest drive", () => {
  assert.equal(matchTripFootage(drives, "2026-12-19T20:06:00", "2026-12-19T20:18:00")?.id, "2026-12-19_19-49-55")
})

test("a trip with no overlapping footage matches nothing", () => {
  assert.equal(matchTripFootage(drives, "2026-12-19T16:35:00", "2026-12-19T16:50:00"), null)
})
