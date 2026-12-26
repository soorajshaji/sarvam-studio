import { copyFileSync } from "node:fs";
import { defineConfig } from "vite";

// Builds the published package: dist/index.js, dist/styles.css (canvas styles) and dist/tokens.css.
// Dependencies stay imports, so the app that uses Studio installs and dedupes them.
export default defineConfig({
  build: {
    target: "es2022",
    outDir: "dist",
    emptyOutDir: true,
    cssCodeSplit: false,
    lib: { entry: "src/index.ts", formats: ["es"], fileName: "index", cssFileName: "styles" },
    rollupOptions: {
      external: [/^react($|\/)/, /^react-dom($|\/)/, /^@xyflow\/react($|\/)/, "lucide-react", "yaml", "qrcode"],
    },
  },
  plugins: [
    {
      name: "copy-tokens",
      closeBundle: () => copyFileSync("src/tokens.css", "dist/tokens.css"),
    },
  ],
});
