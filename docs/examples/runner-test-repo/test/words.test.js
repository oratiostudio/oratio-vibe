"use strict";
const test = require("node:test");
const assert = require("node:assert");
const { count } = require("../src/words.js");

test("counts words", () => {
  assert.strictEqual(count("one two  three"), 3);
  assert.strictEqual(count(" "), 0);
});
