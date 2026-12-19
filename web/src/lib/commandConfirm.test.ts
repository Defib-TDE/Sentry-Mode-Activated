import assert from "node:assert/strict"
import test from "node:test"
import {
  CONFIRM_DELAYS_MS, CONFIRM_LIMIT_MS, STATELESS_SENT_MS, chargingConfirmed, climateConfirmed, flagConfirmed, numberConfirmed, pendingLabel, portConfirmed, sentryConfirmed, tempConfirmed, timedOut,
} from "./commandConfirm.ts"

test("a control stays pending until the reading matches, and gives up at 30 seconds", () => {
  assert.equal(pendingLabel("climate", true), "Turning on…")
  assert.equal(pendingLabel("climate", false), "Turning off…")
  assert.equal(pendingLabel("port", true), "Opening…")
  assert.equal(climateConfirmed(false, true), false)
  assert.equal(climateConfirmed(true, true), true)
  assert.equal(sentryConfirmed("Off", false), true)
  assert.equal(sentryConfirmed("Armed", true), true)
  assert.equal(sentryConfirmed(null, true), false)
  assert.equal(portConfirmed(false, true), false)
  assert.equal(tempConfirmed(21.4, 21.5), true)
  assert.equal(tempConfirmed(22, 21.5), false)
  assert.equal(timedOut(1_000, 1_000 + CONFIRM_LIMIT_MS - 1), false)
  assert.equal(timedOut(1_000, 1_000 + CONFIRM_LIMIT_MS), true)
  assert.deepEqual(CONFIRM_DELAYS_MS, [2_000, 5_000, 10_000, 20_000])
  assert.equal(STATELESS_SENT_MS, 2_000)
  assert.equal(pendingLabel("windows", true), "Venting…")
  assert.equal(flagConfirmed(true, true), true)
  assert.equal(flagConfirmed(null, true), false)
  assert.equal(numberConfirmed(80, 80), true)
  assert.equal(chargingConfirmed(false, true), false)
})
