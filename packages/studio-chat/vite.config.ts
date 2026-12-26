/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Built into the sarvam-studio server, served under /a/<team>/<key>/.
export default defineConfig({
  plugins: [react()],
  base: "./",
  build: { outDir: "../../crates/sarvam-studio-server/web", emptyOutDir: true, target: "es2022" },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test-setup.ts"],
    css: false,
    // CopilotKit imports its own CSS; let Vite handle it.
    server: { deps: { inline: [/@copilotkit/, /@a2ui/] } },
  },
});
