// Renders an SVG to a PNG with a transparent background using the headless Chromium that Playwright caches.
// usage: node render.mjs in.svg out.png size
import { spawn } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
const [, , inp, out, size = "1024"] = process.argv;
const BIN = process.env.CHROME ?? `${process.env.HOME}/Library/Caches/ms-playwright/chromium_headless_shell-1255/chrome-headless-shell-mac-arm64/chrome-headless-shell`;
const port = 9400 + Math.floor(Math.random() * 400);
const proc = spawn(BIN, [`--remote-debugging-port=${port}`, "--no-sandbox", "--hide-scrollbars", "about:blank"], { stdio: "ignore" });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let t; for (let i = 0; i < 40; i++) { try { t = await (await fetch(`http://127.0.0.1:${port}/json`)).json(); if (t.length) break; } catch {} await sleep(250); }
const ws = new WebSocket(t.find((x) => x.type === "page").webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0; const p = new Map();
ws.onmessage = (m) => { const d = JSON.parse(m.data); p.get(d.id)?.(d); };
const send = (method, params = {}) => new Promise((res) => { const i = ++id; p.set(i, res); ws.send(JSON.stringify({ id: i, method, params })); });
const n = Number(size);
await send("Emulation.setDeviceMetricsOverride", { width: n, height: n, deviceScaleFactor: 1, mobile: false });
await send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
const svg = readFileSync(inp, "utf8");
await send("Page.navigate", { url: "data:text/html;base64," + Buffer.from(`<html><body style="margin:0;background:transparent"><img src="data:image/svg+xml;base64,${Buffer.from(svg).toString("base64")}" width="${n}" height="${n}" style="display:block"></body></html>`).toString("base64") });
await sleep(700);
const r = await send("Page.captureScreenshot", { format: "png", captureBeyondViewport: false });
writeFileSync(out, Buffer.from(r.result.data, "base64"));
ws.close(); proc.kill();
