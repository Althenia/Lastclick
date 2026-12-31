import { defineConfig } from "vite";
import solid from "@solidjs/vite-plugin";

// Tauri serves the built files from dist/ and loads the dev server on a fixed port.
export default defineConfig({
  plugins: [solid()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: { target: "es2022", outDir: "dist", emptyOutDir: true },
});
