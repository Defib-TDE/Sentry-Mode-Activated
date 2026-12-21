import assert from "node:assert/strict"
import test from "node:test"
import { act, createElement, useEffect, useState } from "react"
import { MemoryRouter } from "react-router-dom"
import { Window } from "happy-dom"
import { AuthProvider, useAuth } from "./hooks/useAuth.tsx"
import { installUnauthorizedFetch } from "./lib/unauthorizedFetch"

async function withPage(run: (container: HTMLElement, win: Window) => Promise<void>) {
  const win = new Window({ url: "http://localhost/" })
  const values = { window: win, document: win.document, navigator: win.navigator, localStorage: win.localStorage, IS_REACT_ACT_ENVIRONMENT: true }
  const originals = Object.keys(values).map((key) => [key, Object.getOwnPropertyDescriptor(globalThis, key)] as const)
  for (const [key, value] of Object.entries(values)) Object.defineProperty(globalThis, key, { configurable: true, value })
  const { createRoot } = await import("react-dom/client")
  const container = win.document.createElement("div")
  win.document.body.append(container)
  try { await run(container as unknown as HTMLElement, win) }
  finally {
    for (const [key, descriptor] of originals) { if (descriptor) Object.defineProperty(globalThis, key, descriptor); else Reflect.deleteProperty(globalThis, key) }
    win.close()
  }
}

function Gate({ page }: { page: ReturnType<typeof createElement> }) {
  const { state, login } = useAuth()
  if (state === "unauthenticated") {
    return createElement("div", null,
      createElement("p", null, "Sign in"),
      createElement("button", { onClick: () => void login("user", "password").then((error) => {
        const node = document.querySelector("[data-login-error]")
        if (node) node.textContent = error ?? ""
      }) }, "Submit"),
      createElement("output", { "data-login-error": "" }))
  }
  if (state !== "authenticated") return createElement("p", null, state)
  return page
}

test("a login whose session check is false stays on sign-in", async () => {
  await withPage(async (container) => {
    const oldFetch = globalThis.fetch
    globalThis.fetch = async (input) => {
      const url = String(input)
      if (url.includes("/api/auth/check")) return Response.json({ auth_required: true, authenticated: false })
      if (url.includes("/api/auth/login")) return Response.json({ success: true })
      return Response.json({})
    }
    const { createRoot } = await import("react-dom/client")
    const root = createRoot(container)
    try {
      await act(async () => root.render(createElement(AuthProvider, null, createElement(Gate, { page: createElement("p", null, "App") }))))
      await act(async () => { await new Promise((resolve) => setTimeout(resolve, 20)) })
      await act(async () => container.querySelector("button")!.click())
      await act(async () => { await new Promise((resolve) => setTimeout(resolve, 20)) })
      assert.match(container.textContent ?? "", /Sign in/)
      assert.match(container.textContent ?? "", /Sign-in didn't stick on this browser/)
    } finally {
      globalThis.fetch = oldFetch
      await act(async () => root.unmount())
    }
  })
})

async function expectSignIn(load: () => Promise<{ default: React.ComponentType }>, apiPath: string) {
  await withPage(async (container) => {
    const oldFetch = globalThis.fetch
    globalThis.fetch = async (input) => {
      const url = String(input)
      if (url.includes("/api/auth/check")) return Response.json({ auth_required: true, authenticated: true })
      if (url.includes(apiPath)) return Response.json({ error: "Authentication required" }, { status: 401 })
      return Response.json({})
    }
    installUnauthorizedFetch()
    const Page = (await load()).default
    const { createRoot } = await import("react-dom/client")
    const root = createRoot(container)
    try {
      await act(async () => root.render(createElement(AuthProvider, null, createElement(MemoryRouter, null, createElement(Gate, { page: createElement(Page) })))))
      await act(async () => { await new Promise((resolve) => setTimeout(resolve, 40)) })
      assert.match(container.textContent ?? "", /Sign in/)
    } finally {
      globalThis.fetch = oldFetch
      await act(async () => root.unmount())
    }
  })
}

test("a 401 on Trips goes to sign-in", async () => {
  await withPage(async (container) => {
    const oldFetch = globalThis.fetch
    globalThis.fetch = async (input) => {
      const url = String(input)
      if (url.includes("/api/auth/check")) return Response.json({ auth_required: true, authenticated: true })
      if (url.includes("/api/drives")) return Response.json({ error: "Authentication required" }, { status: 401 })
      return Response.json([])
    }
    installUnauthorizedFetch()
    function TripsProbe() {
      const [text, setText] = useState("loading")
      useEffect(() => { void fetch("/api/drives?limit=10").then(() => setText("loaded")) }, [])
      return createElement("p", null, text)
    }
    const { createRoot } = await import("react-dom/client")
    const root = createRoot(container)
    try {
      await act(async () => root.render(createElement(AuthProvider, null, createElement(Gate, { page: createElement(TripsProbe) }))))
      await act(async () => { await new Promise((resolve) => setTimeout(resolve, 40)) })
      assert.match(container.textContent ?? "", /Sign in/)
    } finally {
      globalThis.fetch = oldFetch
      await act(async () => root.unmount())
    }
  })
})

test("a 401 on Dashboard goes to sign-in", async () => {
  await expectSignIn(() => import("./pages/Dashboard.tsx"), "/api/status")
})

test("a 401 on Energy goes to sign-in", async () => {
  await expectSignIn(() => import("./pages/Energy.tsx"), "/api/")
})

test("Dashboard retries a failed status read before showing Unable to connect", async () => {
  await withPage(async (container) => {
    const oldFetch = globalThis.fetch
    let statusCalls = 0
    globalThis.fetch = async (input) => {
      const url = String(input)
      if (url === "/api/status" || url.endsWith("/api/status")) {
        statusCalls++
        if (statusCalls < 3) throw new TypeError("network")
        return Response.json({ cpu_temp: "55000", num_snapshots: "86", snapshot_oldest: "", snapshot_newest: "", total_space: "1000000", free_space: "45000", uptime: "60", drives_active: "yes", udc_state: "configured", wifi_ssid: "Test", wifi_strength: "60/70", wifi_ip: "", ether_ip: "", ether_speed: "", fan_speed: "2000", wifi_rx_bps: 0, wifi_tx_bps: 0, wifi_rate_state: "live" })
      }
      if (url.includes("/api/drives/stats")) return Response.json({ processed_count: 10, drives_count: 2, total_distance_km: 3, total_distance_mi: 2, fsd_percent: 0 })
      if (url.includes("/api/drives/status")) return Response.json({ running: false, phase: "idle", current: 0, total: 0 })
      return Response.json({})
    }
    const { default: Dashboard } = await import("./pages/Dashboard.tsx")
    const { createRoot } = await import("react-dom/client")
    const root = createRoot(container)
    try {
      await act(async () => root.render(createElement(MemoryRouter, null, createElement(Dashboard))))
      await act(async () => { await new Promise((resolve) => setTimeout(resolve, 2500)) })
      assert.ok(statusCalls >= 3)
      assert.doesNotMatch(container.textContent ?? "", /Unable to connect/)
    } finally {
      globalThis.fetch = oldFetch
      await act(async () => root.unmount())
    }
  })
})
