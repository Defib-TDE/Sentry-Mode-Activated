/** How the clip viewer chooses the secure multi-camera connection. */

export interface ViewerHttp2Status {
  enabled?: boolean
  running?: boolean
  port?: number
  http_port?: number
  reason?: string | null
  /** Stay on the current connection without a banner. */
  quiet?: boolean
}

export interface ViewerHere {
  protocol: string
  hostname: string
  port: string
  path: string
  search: string
  /** The page's own negotiated protocol, such as "h2" or "http/1.1". */
  nextHop: string | null
}

export type ViewerDecision =
  | { kind: "stay" }
  | { kind: "redirect"; url: string }
  | { kind: "plain"; url: string }
  | { kind: "notice"; tone: "cert" | "down" | "protocol"; detail: string }

const DOWN = "The secure viewer is not available. Playback stays on the regular connection."

export function hostForUrl(hostname: string): string {
  return hostname.includes(":") ? `[${hostname}]` : hostname
}

export function secureViewerUrl(here: ViewerHere, port: number): string {
  const params = new URLSearchParams(here.search.startsWith("?") ? here.search.slice(1) : here.search)
  params.delete("viewer")
  params.delete("why")
  const query = params.toString()
  return `https://${hostForUrl(here.hostname)}:${port}${here.path}${query ? `?${query}` : ""}`
}

export function plainViewerUrl(here: ViewerHere, httpPort: number): string {
  const port = httpPort === 80 ? "" : `:${httpPort}`
  return `http://${hostForUrl(here.hostname)}${port}${here.path}?viewer=plain&why=protocol`
}

function onSecurePort(here: ViewerHere, status: ViewerHttp2Status): boolean {
  return here.protocol === "https:" && here.port === String(status.port ?? "")
}

/**
 * Pick the connection. A failed probe never navigates away, so a certificate
 * warning cannot replace the picture with a blank page.
 */
export function decide(status: ViewerHttp2Status, here: ViewerHere, probe: "up" | "failed" | "skipped"): ViewerDecision {
  const params = new URLSearchParams(here.search.startsWith("?") ? here.search.slice(1) : here.search)
  if (params.get("viewer") === "plain") {
    return params.get("why") === "protocol"
      ? { kind: "notice", tone: "protocol", detail: "This browser did not open the secure viewer over HTTP/2. Playback stays on the regular connection." }
      : { kind: "stay" }
  }
  if (status.enabled !== true) return { kind: "stay" }
  if (status.running !== true || !status.port) {
    if (status.quiet || !status.reason) return { kind: "stay" }
    return { kind: "notice", tone: "down", detail: status.reason || DOWN }
  }
  if (onSecurePort(here, status)) {
    if (here.nextHop === "http/1.1" || here.nextHop === "http/1.0") {
      return { kind: "plain", url: plainViewerUrl(here, status.http_port || 80) }
    }
    return { kind: "stay" }
  }
  if (here.nextHop === "h2" || here.nextHop === "h3") return { kind: "stay" }
  if (probe === "failed") {
    return { kind: "notice", tone: "cert", detail: "The secure viewer needs a certificate this browser has not trusted yet. Playback stays here. Download the certificate and trust it once, then open the secure viewer. The home-screen app uses that connection only after the certificate is trusted." }
  }
  if (probe === "up") return { kind: "redirect", url: secureViewerUrl(here, status.port) }
  return { kind: "stay" }
}
