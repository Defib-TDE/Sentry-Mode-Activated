import type { ReactNode } from "react"
import { cn } from "@/lib/utils"

export function Stat({ label, value, sub, tone = "ok" }: {
  label: string
  value: string
  sub?: string
  tone?: "ok" | "warn" | "bad"
}) {
  return (
    <div className="glass-card px-4 py-3">
      <div className="text-[11px] font-medium uppercase tracking-wide text-slate-500">{label}</div>
      <div className={cn(
        "mt-1 text-[clamp(1.6rem,4vw,2.4rem)] font-semibold leading-none tracking-tight tabular-nums",
        tone === "bad" && "text-red-300",
        tone === "warn" && "text-amber-300",
        tone === "ok" && "text-slate-100",
      )}>{value}</div>
      {sub && <div className="mt-1 text-xs text-slate-500">{sub}</div>}
    </div>
  )
}

export function Panel({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
  return (
    <section className="glass-card p-4">
      <div className="mb-3 flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-sm font-semibold text-slate-200">{title}</h2>
        {hint && <p className="text-xs text-slate-500">{hint}</p>}
      </div>
      {children}
    </section>
  )
}
