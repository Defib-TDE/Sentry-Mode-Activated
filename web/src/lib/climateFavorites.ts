/** Cabin favorites for this browser. Stored as Fahrenheit so a unit change does not move them. */

const KEY = "sentryusb-climate-favorites"
export const DEFAULT_FAVORITES_F = [68, 70, 72]
export const MAX_FAVORITES = 4
const F_MIN = 59
const F_MAX = 82

export function clampFavoriteF(value: number): number {
  if (!Number.isFinite(value)) return 70
  return Math.min(F_MAX, Math.max(F_MIN, Math.round(value)))
}

export function cToFavoriteF(celsius: number): number {
  return clampFavoriteF((celsius * 9) / 5 + 32)
}

export function favoriteToC(fahrenheit: number): number {
  return Math.round(((clampFavoriteF(fahrenheit) - 32) * 5) / 9 * 10) / 10
}

/** 68, 70 and 72 °F read as 20, 21 and 22 °C. */
export function favoriteLabel(fahrenheit: number, tempF: boolean): number {
  return tempF ? clampFavoriteF(fahrenheit) : Math.round(((clampFavoriteF(fahrenheit) - 32) * 5) / 9)
}

export function labelToFavoriteF(shown: number, tempF: boolean): number {
  return tempF ? clampFavoriteF(shown) : cToFavoriteF(shown)
}

export function sanitizeFavorites(value: unknown): number[] {
  if (!Array.isArray(value)) return [...DEFAULT_FAVORITES_F]
  const next = value
    .map((item) => (typeof item === "number" ? clampFavoriteF(item) : Number.NaN))
    .filter((item) => Number.isFinite(item))
    .slice(0, MAX_FAVORITES)
  return next.length ? next : [...DEFAULT_FAVORITES_F]
}

export function loadFavorites(): number[] {
  try {
    return sanitizeFavorites(JSON.parse(localStorage.getItem(KEY) ?? ""))
  } catch {
    return [...DEFAULT_FAVORITES_F]
  }
}

export function saveFavorites(values: number[]) {
  const next = sanitizeFavorites(values)
  try { localStorage.setItem(KEY, JSON.stringify(next)) } catch { /* private mode */ }
  return next
}
