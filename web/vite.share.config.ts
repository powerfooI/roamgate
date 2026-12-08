import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";

/**
 * The script of a Work board shared as static pages (src/shareBoard.ts),
 * built as a classic script into contract/assets/js: the server embeds it
 * and writes it next to the pages it renders (roamgate_work::share).
 * Minified: it carries marked and the app's sanitizer, read by nobody.
 * `ROAMGATE_HELPER_OUT_DIR` builds elsewhere (the test comparing the
 * build with the committed file).
 */
export default defineConfig({
  logLevel: "warn",
  publicDir: false,
  build: {
    // The app's own browser baseline (vite.config.ts).
    target: ["es2020", "edge88", "firefox78", "chrome87", "safari14"],
    outDir:
      process.env.ROAMGATE_HELPER_OUT_DIR ??
      fileURLToPath(new URL("../contract/assets/js", import.meta.url)),
    emptyOutDir: false,
    minify: true,
    copyPublicDir: false,
    rolldownOptions: { output: { comments: false } },
    lib: {
      entry: fileURLToPath(new URL("./src/shareBoard.ts", import.meta.url)),
      formats: ["iife"],
      name: "roamgateShareBoard",
      fileName: () => "share-board.js",
    },
  },
});
