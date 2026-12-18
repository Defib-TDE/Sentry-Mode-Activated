const KEY = "sentryusb-theme"

export type ThemeName = "dark" | "black" | "light"

const ORDER: ThemeName[] = ["dark", "black", "light"]
const COLORS: Record<ThemeName, string> = { dark: "#07080c", black: "#000000", light: "#f2f4f7" }

export function currentTheme(): ThemeName {
  const value = document.documentElement.dataset.theme
  return value === "light" || value === "black" ? value : "dark"
}

export function applyTheme(theme: ThemeName) {
  document.documentElement.dataset.theme = theme
  try { localStorage.setItem(KEY, theme) } catch { /* private mode */ }
  document.querySelector('meta[name="theme-color"]')?.setAttribute("content", COLORS[theme])
}

export function nextTheme(theme: ThemeName = currentTheme()): ThemeName {
  return ORDER[(ORDER.indexOf(theme) + 1) % ORDER.length]
}

export function themeAction(theme: ThemeName): string {
  if (theme === "dark") return "True black"
  if (theme === "black") return "Light"
  return "Dark"
}

export function toggleTheme() {
  applyTheme(nextTheme())
}
