"use strict";
const test = require("node:test");
const assert = require("node:assert");
const { createHash } = require("node:crypto");
const { existsSync, readFileSync } = require("node:fs");

// The agent cannot run commands, so it cannot work this out by itself: the failed test tells it.
test("checksum.txt, when there is one, holds the SHA-256 of poem.txt", () => {
  if (!existsSync("checksum.txt")) return;
  const expected = createHash("sha256").update(readFileSync("poem.txt")).digest("hex");
  const found = readFileSync("checksum.txt", "utf8").trim();
  assert.ok(found === expected, `checksum.txt should hold ${expected} but holds ${found.slice(0, 80)}`);
});
