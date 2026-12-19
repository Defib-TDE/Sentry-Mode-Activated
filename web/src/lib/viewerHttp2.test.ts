import assert from "node:assert/strict"
import test from "node:test"
import { decide, type ViewerHere, type ViewerHttp2Status } from "./viewerHttp2.ts"

const here = (extra: Partial<ViewerHere> = {}): ViewerHere => ({
  protocol: "http:",
  hostname: "sentrymode.local",
  port: "",
  path: "/viewer",
  search: "",
  nextHop: "http/1.1",
  ...extra,
})

const on: ViewerHttp2Status = { enabled: true, running: true, port: 8444, http_port: 80 }

test("a missing or off setting stays on the current connection", () => {
  assert.equal(decide({}, here(), "up").kind, "stay")
  assert.equal(decide({ enabled: false, running: true, port: 8444 }, here(), "up").kind, "stay")
})

test("a failed handshake stays and explains the certificate", () => {
  const decision = decide(on, here(), "failed")
  assert.equal(decision.kind, "notice")
  if (decision.kind === "notice") assert.equal(decision.tone, "cert")
})

test("a working secure connection is opened, and an existing http/2 page stays", () => {
  const redirect = decide(on, here(), "up")
  assert.equal(redirect.kind, "redirect")
  if (redirect.kind === "redirect") assert.equal(redirect.url, "https://sentrymode.local:8444/viewer")
  assert.equal(decide(on, here({ nextHop: "h2" }), "skipped").kind, "stay")
})

test("http/1.1 on the secure port falls back to the regular port", () => {
  const decision = decide(on, here({ protocol: "https:", port: "8444", nextHop: "http/1.1" }), "up")
  assert.equal(decision.kind, "plain")
  if (decision.kind === "plain") assert.equal(decision.url, "http://sentrymode.local/viewer?viewer=plain&why=protocol")
})

test("a listener that did not start explains a certificate failure and stays quiet when the port is taken", () => {
  const explained = decide({ enabled: true, running: false, quiet: false, reason: "The certificate could not be created. Playback stays on the regular connection." }, here(), "up")
  assert.equal(explained.kind, "notice")
  const quiet = decide({ enabled: true, running: false, quiet: true }, here(), "up")
  assert.equal(quiet.kind, "stay")
})
