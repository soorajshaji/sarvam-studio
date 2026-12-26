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
      // CSS is never external: it goes into styles.css, so the JS imports no stylesheet
      // (which plain Node, such as a test runner, could not load).
      external: (id) => !id.endsWith(".css") && /^(react|react-dom|@xyflow\/react)($|\/)|^(lucide-react|yaml|qrcode)$/.test(id),
    },
  },
  plugins: [
    {
      name: "copy-tokens",
      closeBundle: () => copyFileSync("src/tokens.css", "dist/tokens.css"),
    },
  ],
});
