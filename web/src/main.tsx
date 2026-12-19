import { StrictMode } from "react"
import { createRoot } from "react-dom/client"
import { applyStoredAppearance } from "./lib/appearance"
import "./index.css"

// Cookie-authenticated changes must send this header. A page on another
// site can include the cookie, but it cannot set a custom header.
const nativeFetch = window.fetch.bind(window)
window.fetch = (input, init) => {
  const method = (init?.method ?? (input instanceof Request ? input.method : "GET")).toUpperCase()
  if (method === "GET" || method === "HEAD" || method === "OPTIONS") return nativeFetch(input, init)
  const headers = new Headers(init?.headers ?? (input instanceof Request ? input.headers : undefined))
  if (!headers.has("X-SentryUSB-Request")) headers.set("X-SentryUSB-Request", "1")
  return nativeFetch(input, { ...init, headers })
}

applyStoredAppearance()
import App from "./App"
import { DeveloperWatermark } from "./components/layout/DeveloperBuild"

if (import.meta.env.PROD && "serviceWorker" in navigator) {
  window.addEventListener("load", () => {
    navigator.serviceWorker.register("/sw.js").catch(() => {})
  })
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
    <DeveloperWatermark />
  </StrictMode>
)
