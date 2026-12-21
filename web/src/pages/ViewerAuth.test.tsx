import assert from "node:assert/strict"
import test from "node:test"
import { act, createElement } from "react"
import { Window } from "happy-dom"
import { AuthProvider, useAuth } from "../hooks/useAuth.tsx"
import Viewer from "./Viewer.tsx"
import { installUnauthorizedFetch } from "../lib/unauthorizedFetch"

function Gate() {
  const { state } = useAuth()
  if (state === "unauthenticated") return createElement("p", null, "Sign in")
  if (state !== "authenticated") return createElement("p", null, state)
  return createElement(Viewer)
}

test("a Viewer 401 shows sign-in and does not crash", async () => {
  const win = new Window({ url: "http://localhost/viewer", width: 1280, height: 900 })
  const values = { window: win, document: win.document, navigator: win.navigator, IS_REACT_ACT_ENVIRONMENT: true,
    HTMLInputElement: win.HTMLInputElement, HTMLTextAreaElement: win.HTMLTextAreaElement,
    requestAnimationFrame: win.requestAnimationFrame.bind(win), cancelAnimationFrame: win.cancelAnimationFrame.bind(win) }
  const originals = Object.keys(values).map((key) => [key, Object.getOwnPropertyDescriptor(globalThis, key)] as const)
  for (const [key, value] of Object.entries(values)) Object.defineProperty(globalThis, key, { configurable: true, value })
  const oldFetch = globalThis.fetch
  globalThis.fetch = async (input) => {
    const url = String(input)
    if (url.includes("/api/auth/check")) return Response.json({ auth_required: true, authenticated: true })
    if (url.startsWith("/api/clips")) return Response.json({ error: "Authentication required" }, { status: 401 })
    return Response.json({})
  }
  installUnauthorizedFetch()
  const { createRoot } = await import("react-dom/client")
  const container = win.document.createElement("div")
  win.document.body.append(container)
  const root = createRoot(container)
  try {
    await act(async () => root.render(createElement(AuthProvider, null, createElement(Gate))))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 30)) })
    assert.equal(container.textContent, "Sign in")
    assert.ok(!container.textContent?.includes("Something went wrong"))
  } finally {
    await act(async () => root.unmount())
    globalThis.fetch = oldFetch
    for (const [key, descriptor] of originals) { if (descriptor) Object.defineProperty(globalThis, key, descriptor); else Reflect.deleteProperty(globalThis, key) }
    win.close()
  }
})
