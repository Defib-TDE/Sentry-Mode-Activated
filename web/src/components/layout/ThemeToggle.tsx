import { useEffect, useState } from "react"
import { applyTheme, currentTheme, type ThemeName } from "@/lib/theme"
import { cn } from "@/lib/utils"

export function ThemeToggle({ className, compact = false }: { className?: string; compact?: boolean }) {
  const [theme, setTheme] = useState<ThemeName>("dark")
  useEffect(() => { setTheme(currentTheme()) }, [])
  const next = theme === "light" ? "dark" : "light"
  return (
    <button
      type="button"
      className={cn("inline-flex min-h-11 items-center justify-center rounded-xl px-3 text-sm font-medium text-slate-300 transition active:scale-[0.97] hover:bg-white/10", className)}
      aria-label={theme === "light" ? "Switch to dark" : "Switch to light"}
      onClick={() => { applyTheme(next); setTheme(next) }}
    >
      {compact ? (theme === "light" ? "Dark" : "Light") : (theme === "light" ? "Dark mode" : "Light mode")}
    </button>
  )
}
