import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
// `vitest/config` étend la config Vite avec la clé `test`.
import { defineConfig } from "vitest/config";

// Port fixe : Tauri s'y connecte en dev (voir crates/app/tauri.conf.json).
export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/crates/**", "**/target/**"] },
  },
  build: {
    target: "es2023",
    sourcemap: true,
  },
  test: {
    environment: "node",
    // Les feuilles de style sont lues en texte brut (`?raw`) par `styles/motion.test.ts`.
    css: { include: [/\.css/] },
  },
});
