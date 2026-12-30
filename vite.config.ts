import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { readFileSync } from "node:fs";

const tauriConf = JSON.parse(readFileSync(new URL("./src-tauri/tauri.conf.json", import.meta.url), "utf8"));

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1421, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
  // `ppnpm run build && pnpm exec vite preview` serves the production bundle with the same CSP the desktop app
  // enforces, so a policy violation shows up in a normal browser console.
  preview: { port: 4173, headers: { "Content-Security-Policy": tauriConf.app.security.csp } },
  build: { chunkSizeWarningLimit: 4000 },
  // styles.css is read as text by the theme contrast test. Primer is inlined so that component tests can load its CSS imports.
  test: { environment: "node", include: ["src/**/*.test.ts"], css: { include: [/styles\.css/] }, server: { deps: { inline: ["@primer/react"] } } },
});
