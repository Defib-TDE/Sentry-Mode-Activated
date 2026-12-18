export function pathUnder(path: string, base: string) {
  return path === base || path.startsWith(`${base}/`)
}

export function tripsActive(path: string) {
  return ["/drives", "/charging", "/safety", "/fsd"].some((base) => pathUnder(path, base))
}

export function libraryActive(path: string) {
  return pathUnder(path, "/files") || pathUnder(path, "/snapshots")
}

export function moreActive(path: string) {
  return ["/more", "/notifications", "/terminal", "/support", "/community", "/health"].some((base) => pathUnder(path, base))
}
