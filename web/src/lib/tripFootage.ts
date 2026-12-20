/** Wall-clock seconds from a TeslaCam stamp or a drives API time. */
export function wallSeconds(value: string): number | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})[T_ ](\d{2})[:-](\d{2})[:-](\d{2})/.exec(value)
  if (!match) return null
  return Date.UTC(+match[1], +match[2] - 1, +match[3], +match[4], +match[5], +match[6]) / 1000
}

export interface FootageDrive {
  id: string
  start: string
  end: string
}

/** The drive whose footage overlaps the trip the most. No overlap means no footage. */
export function matchTripFootage<T extends FootageDrive>(drives: T[], start: string, end: string): T | null {
  const tripStart = wallSeconds(start)
  const tripEnd = wallSeconds(end)
  if (tripStart === null || tripEnd === null) return null
  let best: { overlap: number; drive: T } | null = null
  for (const drive of drives) {
    const from = wallSeconds(drive.start)
    const last = wallSeconds(drive.end)
    if (from === null || last === null) continue
    const overlap = Math.min(tripEnd, last + 60) - Math.max(tripStart, from)
    if (overlap <= 0) continue
    if (!best || overlap > best.overlap) best = { overlap, drive }
  }
  return best?.drive ?? null
}
