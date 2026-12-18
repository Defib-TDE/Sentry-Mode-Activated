import { useEffect, useState } from "react"
import { applyTheme, currentTheme, nextTheme, themeAction, type ThemeName } from "@/lib/theme"
import { cn } from "@/lib/utils"

export function ThemeToggle({ className, compact = false }: { className?: string; compact?: boolean }) {
  const [theme, setTheme] = useState<ThemeName>("dark")
  useEffect(() => { setTheme(currentTheme()) }, [])
  const upcoming = nextTheme(theme)
  return (
    <button
      type="button"
      className={cn("inline-flex min-h-11 items-center justify-center rounded-xl px-3 text-sm font-medium text-slate-300 transition active:scale-[0.97] hover:bg-white/10", compact && "px-2 text-xs", className)}
      aria-label={`Switch to ${themeAction(theme).toLowerCase()}`}
      onClick={() => { applyTheme(upcoming); setTheme(upcoming) }}
    >
      {themeAction(theme)}
    </button>
  )
}
