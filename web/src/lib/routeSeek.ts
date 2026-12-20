import { wallSeconds } from "./tripFootage.ts"

export interface RoutePoint {
  lat: number
  lon: number
  /** Milliseconds. Values above 1e12 are wall-clock; smaller values are offsets from the trip start. */
  timeMs: number
}

/** Nearest route point to a map tap. */
export function nearestRouteIndex(points: RoutePoint[], lat: number, lon: number): number {
  let best = 0
  let bestDist = Infinity
  points.forEach((point, index) => {
    const dist = (point.lat - lat) ** 2 + (point.lon - lon) ** 2
    if (dist < bestDist) {
      bestDist = dist
      best = index
    }
  })
  return best
}

/** Seconds into the matched footage for a route point. Null when the moment is outside the footage. */
export function footageOffset(tripStart: string, pointTimeMs: number, footageStart: string, footageEnd: string): number | null {
  const trip = wallSeconds(tripStart)
  const from = wallSeconds(footageStart)
  const to = wallSeconds(footageEnd)
  if (trip === null || from === null || to === null) return null
  const wall = pointTimeMs > 1e12 ? pointTimeMs / 1000 : trip + pointTimeMs / 1000
  if (wall < from || wall > to + 60) return null
  return Math.max(0, wall - from)
}

/** Which one-minute file holds this offset, and the seconds into that file. */
export function segmentAt(offset: number, segmentSeconds = 60): { index: number; into: number } {
  const index = Math.max(0, Math.floor(offset / segmentSeconds))
  return { index, into: offset - index * segmentSeconds }
}
