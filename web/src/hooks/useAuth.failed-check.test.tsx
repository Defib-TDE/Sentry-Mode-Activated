import assert from "node:assert/strict"
import test from "node:test"
import { act, createElement } from "react"
import { Window } from "happy-dom"
import { AuthProvider, useAuth } from "./useAuth.tsx"

test("a failed auth check is not treated as a signed-in session", async () => {
  const win = new Window({ url: "http://localhost/" })
  const values = { window: win, document: win.document, navigator: win.navigator, IS_REACT_ACT_ENVIRONMENT: true }
  const originals = Object.keys(values).map((key) => [key, Object.getOwnPropertyDescriptor(globalThis, key)] as const)
  for (const [key, value] of Object.entries(values)) Object.defineProperty(globalThis, key, { configurable: true, value })
  const oldFetch = globalThis.fetch
  globalThis.fetch = async () => { throw new Error("network") }
  function Probe() {
    const auth = useAuth()
    return createElement("output", null, auth.state)
  }
  const { createRoot } = await import("react-dom/client")
  const container = win.document.createElement("div")
  win.document.body.append(container)
  const root = createRoot(container)
  try {
    await act(async () => root.render(createElement(AuthProvider, null, createElement(Probe))))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 20)) })
    assert.equal(container.querySelector("output")?.textContent, "unreachable")
    assert.notEqual(container.querySelector("output")?.textContent, "authenticated")
  } finally {
    await act(async () => root.unmount())
    globalThis.fetch = oldFetch
    for (const [key, descriptor] of originals) { if (descriptor) Object.defineProperty(globalThis, key, descriptor); else Reflect.deleteProperty(globalThis, key) }
    win.close()
  }
})
