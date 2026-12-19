import { useEffect, useState } from "react"
import { decide, secureViewerUrl, type ViewerHere, type ViewerHttp2Status } from "@/lib/viewerHttp2"

function here(): ViewerHere {
  const nav = performance.getEntriesByType?.("navigation")?.[0] as { nextHopProtocol?: string } | undefined
  return {
    protocol: location.protocol,
    hostname: location.hostname,
    port: location.port,
    path: location.pathname || "/viewer",
    search: location.search,
    nextHop: nav?.nextHopProtocol || null,
  }
}

async function probe(hostname: string, port: number, signal: AbortSignal): Promise<"up" | "failed"> {
  const timer = AbortSignal.timeout(4000)
  const stop = AbortSignal.any([signal, timer])
  try {
    const response = await fetch(`https://${hostname.includes(":") ? `[${hostname}]` : hostname}:${port}/api/auth/check`, {
      credentials: "include",
      signal: stop,
    })
    return response.status === 200 || response.status === 401 ? "up" : "failed"
  } catch {
    return "failed"
  }
}

/** Shown on the viewer. Sends the browser to the secure connection only after that connection answers. */
export default function ViewerHttp2Banner() {
  const [notice, setNotice] = useState<{ tone: "cert" | "down" | "protocol"; detail: string; open?: string } | null>(null)

  useEffect(() => {
    const controller = new AbortController()
    void (async () => {
      try {
        const response = await fetch("/api/viewer-http2", { signal: controller.signal })
        if (!response.ok) return
        const status = await response.json() as ViewerHttp2Status
        const place = here()
        const shouldProbe = status.enabled === true && status.running === true && status.port
          && place.protocol !== "https:"
          && place.nextHop !== "h2" && place.nextHop !== "h3"
          && !place.search.includes("viewer=plain")
        const result = shouldProbe && status.port ? await probe(place.hostname, status.port, controller.signal) : "skipped"
        if (controller.signal.aborted) return
        const decision = decide(status, place, result)
        if (decision.kind === "redirect" || decision.kind === "plain") {
          location.assign(decision.url)
          return
        }
        if (decision.kind === "notice") {
          const open = decision.tone === "cert" && status.port ? secureViewerUrl(place, status.port) : undefined
          setNotice({ tone: decision.tone, detail: decision.detail, open })
          if (decision.tone !== "down") {
            void fetch("/api/viewer-http2/fallback", {
              method: "POST",
              headers: { "Content-Type": "application/json" },
              body: JSON.stringify({ reason: decision.tone === "cert" ? "handshake" : "protocol" }),
            }).catch(() => {})
          }
        }
      } catch {
        // The viewer keeps the connection it already has.
      }
    })()
    return () => controller.abort()
  }, [])

  if (!notice) return null
  return <ViewerHttp2Card detail={notice.detail} download={notice.tone === "cert"} open={notice.open} />
}

export function ViewerHttp2Card({ detail, download, open }: { detail: string; download?: boolean; open?: string }) {
  return (
    <div className="viewer-h2-note rounded-xl border px-3 py-3 text-sm" role="status">
      <p>{detail}</p>
      {download && (
        <div className="mt-2 flex flex-wrap gap-2">
          <button type="button" className="min-h-11 rounded-full px-4 text-sm font-semibold text-white" style={{ background: "var(--color-accent)" }}
            onClick={() => { window.location.href = "/api/viewer-http2/ca" }}>
            Download certificate
          </button>
          {open && (
            <a className="inline-flex min-h-11 items-center rounded-full bg-white/10 px-4 text-sm font-semibold" href={open}>
              Open secure viewer
            </a>
          )}
        </div>
      )}
    </div>
  )
}
