import assert from "node:assert/strict"
import test from "node:test"
import { readFileSync } from "node:fs"
import vm from "node:vm"

const context = { module: { exports: {} } }
vm.runInNewContext(readFileSync(new URL("../public/sw-fallback.js", import.meta.url), "utf8"), context)
const { navigationResponse } = context.module.exports

test("a single navigation failure retries and uses the retry response", async () => {
  let calls = 0
  const response = await navigationResponse({ url: "/" }, {
    fetch: async () => {
      calls++
      if (calls === 1) throw new Error("handshake")
      return { ok: true, source: "retry" }
    },
    wait: async () => {},
    online: () => true,
    offlinePage: async () => ({ source: "offline" }),
  })
  assert.equal(calls, 2)
  assert.equal(response.source, "retry")
})

test("offline page is used only when the retry and the health probe both fail", async () => {
  const response = await navigationResponse({ url: "/" }, {
    fetch: async () => { throw new Error("down") },
    wait: async () => {},
    online: () => true,
    offlinePage: async () => ({ source: "offline" }),
  })
  assert.equal(response.source, "offline")
})

test("a reachable Pi does not get the offline page after a navigation failure", async () => {
  await assert.rejects(() => navigationResponse({ url: "/" }, {
    fetch: async (input) => {
      if (input === "/api/health") return { ok: true }
      throw new Error("navigation")
    },
    wait: async () => {},
    online: () => true,
    offlinePage: async () => ({ source: "offline" }),
  }), /navigation failed/)
})
