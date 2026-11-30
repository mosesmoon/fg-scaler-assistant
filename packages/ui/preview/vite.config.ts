import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// Static preview gallery: `npm run preview -w @fgsa/ui`, then open the printed URL.
// Query parameters: ?theme=dark|light|auto  ?lang=zh-TW|en  ?dialog=consent|warning|danger|experimental
export default defineConfig({
  root: __dirname,
  plugins: [react()],
  server: { port: 5174, fs: { allow: [".."] } },
  build: { outDir: "../dist-preview", emptyOutDir: true },
});
