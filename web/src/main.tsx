import { StrictMode } from "react"
import { createRoot } from "react-dom/client"
import { applyStoredAppearance } from "./lib/appearance"
import "./index.css"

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
