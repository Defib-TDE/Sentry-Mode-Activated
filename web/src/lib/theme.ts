const KEY = "sentryusb-theme"

export type ThemeName = "dark" | "light"

export function currentTheme(): ThemeName {
  return document.documentElement.dataset.theme === "light" ? "light" : "dark"
}

export function applyTheme(theme: ThemeName) {
  document.documentElement.dataset.theme = theme
  try { localStorage.setItem(KEY, theme) } catch { /* private mode */ }
  document.querySelector('meta[name="theme-color"]')?.setAttribute("content", theme === "light" ? "#f3f5f8" : "#07090c")
}

export function toggleTheme() {
  applyTheme(currentTheme() === "light" ? "dark" : "light")
}
