import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

const fake = (file: string) => fileURLToPath(new URL(`./src/test/${file}`, import.meta.url));

// The panel imports `@decky/ui` and `@decky/api`, which only exist inside Steam: tests get small fakes.
export default defineConfig({
  esbuild: { jsx: "automatic" },
  define: { __FGSA_VERSION__: JSON.stringify("0.0.0-test") },
  resolve: {
    alias: {
      "@decky/ui": fake("fake-decky-ui.tsx"),
      "@decky/api": fake("fake-decky-api.ts"),
    },
  },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test/setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    css: false,
  },
});
