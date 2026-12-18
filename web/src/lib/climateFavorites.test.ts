import assert from "node:assert/strict"
import test from "node:test"
import { DEFAULT_FAVORITES_F, favoriteLabel, labelToFavoriteF, sanitizeFavorites } from "./climateFavorites.ts"

test("the default favorites read as 68 70 72 F and 20 21 22 C", () => {
  assert.deepEqual(DEFAULT_FAVORITES_F.map((value) => favoriteLabel(value, true)), [68, 70, 72])
  assert.deepEqual(DEFAULT_FAVORITES_F.map((value) => favoriteLabel(value, false)), [20, 21, 22])
})

test("a chip stays inside the cabin range and a bad list falls back", () => {
  assert.equal(labelToFavoriteF(10, false), 59)
  assert.equal(labelToFavoriteF(90, true), 82)
  assert.deepEqual(sanitizeFavorites(["nope", 1, 2, 3, 4, 5]), [59, 59, 59, 59])
  assert.deepEqual(sanitizeFavorites(null), [68, 70, 72])
})
