import { StrictMode } from "react"
import { createRoot } from "react-dom/client"
import { applyStoredAppearance } from "./lib/appearance"
import { installUnauthorizedFetch } from "./lib/unauthorizedFetch"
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
installUnauthorizedFetch()

applyStoredAppearance()
import App from "./App"
import { DeveloperWatermark } from "./components/layout/DeveloperBuild"

if (import.meta.env.PROD && "serviceWorker" in navigator) {
  window.addEventListener("load", () => {
    navigator.serviceWorker.register("/sw.js").then((registration) => {
      registration.addEventListener("updatefound", () => {
        const worker = registration.installing
        worker?.addEventListener("statechange", () => {
          if (worker.state === "installed" && navigator.serviceWorker.controller) {
            const banner = document.createElement("button")
            banner.type = "button"
            banner.textContent = "Updated, reload"
            banner.className = "fixed bottom-20 left-1/2 z-[900] min-h-11 -translate-x-1/2 rounded-full bg-blue-500 px-4 text-sm font-semibold text-white"
            banner.onclick = () => window.location.reload()
            document.body.append(banner)
          }
        })
      })
      void registration.update()
    }).catch(() => {})
  })
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
    <DeveloperWatermark />
  </StrictMode>
)
