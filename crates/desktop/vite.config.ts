import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Tauri's recommended settings: a fixed port Tauri waits for, Tauri's own output left on screen, and a build target
// the WebKitGTK webview supports.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  build: { target: "safari13", outDir: "dist" },
});
