// Bundles the panel the way Decky's template (`@decky/rollup`) does: one ES module `dist/index.js`
// with React, `@decky/ui` and the JSX runtime taken from the globals Decky's frontend provides, and
// `@decky/manifest` (plugin.json) inlined.
//
// The template's helper package is not used directly: it loads `@rollup/plugin-typescript`, which
// needs the TypeScript 5 API, while this workspace's hoisted TypeScript is 7. The same plugin list
// is written out here with esbuild doing the TypeScript / JSX transform (type checking is the
// separate `tsc --noEmit` step of `npm run build`). Two more small plugins adapt `@fgsa/ui`'s
// sources, which have CSS imports and one `import.meta.env` check:
//  * `.css` imports become a module that adds the stylesheet to the page once (the CSS is scoped to
//    `.fgsa-root`, see packages/ui/README.md), so no separate file has to be loaded;
//  * `import.meta.env` (a Vite feature) is replaced, because Decky may evaluate the bundle where
//    `import.meta` does not exist.
import { readFileSync } from "node:fs";
import commonjs from "@rollup/plugin-commonjs";
import json from "@rollup/plugin-json";
import { nodeResolve } from "@rollup/plugin-node-resolve";
import replace from "@rollup/plugin-replace";
import { transform } from "esbuild";
import del from "rollup-plugin-delete";
import externalGlobals from "rollup-plugin-external-globals";
import importAssets from "rollup-plugin-import-assets";

const manifest = JSON.parse(readFileSync(new URL("./plugin.json", import.meta.url), "utf-8"));
const pkg = JSON.parse(readFileSync(new URL("./package.json", import.meta.url), "utf-8"));

const esbuildTypeScript = () => ({
  name: "fgsa-esbuild-typescript",
  async transform(code, id) {
    const path = id.split("?")[0];
    if (!/\.(ts|tsx|mts|cts)$/.test(path) || path.endsWith(".d.ts")) return null;
    const loader = path.endsWith("x") ? "tsx" : "ts";
    const result = await transform(code, {
      loader,
      jsx: "automatic",
      target: "es2020",
      sourcefile: path,
      sourcemap: true,
      tsconfigRaw: { compilerOptions: { jsx: "react-jsx", useDefineForClassFields: true } },
    });
    return { code: result.code, map: result.map };
  },
});

const inlineCss = () => ({
  name: "fgsa-inline-css",
  transform(code, id) {
    const path = id.split("?")[0];
    if (!path.endsWith(".css")) return null;
    const name = JSON.stringify(path.split("/").pop());
    return {
      code:
        `const css = ${JSON.stringify(code)};\n` +
        `if (typeof document !== "undefined") {\n` +
        `  const style = document.createElement("style");\n` +
        `  style.setAttribute("data-fgsa", ${name});\n` +
        `  style.textContent = css;\n` +
        `  document.head.appendChild(style);\n` +
        `}\n` +
        `export default css;\n`,
      map: null,
    };
  },
});

const noImportMeta = () => ({
  name: "fgsa-no-import-meta",
  transform(code) {
    if (!code.includes("import.meta.env")) return null;
    return { code: code.replace(/import\.meta\.env/g, "({})"), map: null };
  },
});

export default {
  input: "./src/index.tsx",
  plugins: [
    del({ targets: "./dist/*", force: true }),
    inlineCss(),
    noImportMeta(),
    esbuildTypeScript(),
    json(),
    commonjs(),
    nodeResolve({ browser: true, extensions: [".mjs", ".js", ".json", ".ts", ".tsx"] }),
    externalGlobals({
      react: "SP_REACT",
      "react/jsx-runtime": "SP_JSX",
      "react-dom": "SP_REACTDOM",
      "@decky/ui": "DFL",
      "@decky/manifest": JSON.stringify(manifest),
    }),
    replace({
      preventAssignment: false,
      "process.env.NODE_ENV": JSON.stringify(process.env.NODE_ENV || "production"),
      __FGSA_VERSION__: JSON.stringify(pkg.version),
    }),
    importAssets({ publicPath: `http://127.0.0.1:1337/plugins/${manifest.name}/` }),
  ],
  context: "window",
  external: ["react", "react/jsx-runtime", "react-dom", "@decky/ui"],
  treeshake: {
    // Assume all external modules have imports with side effects (the default) while allowing decky libraries to treeshake
    pureExternalImports: { pure: ["@decky/ui", "@decky/api"] },
    preset: "smallest",
  },
  output: {
    dir: "dist",
    format: "esm",
    sourcemap: true,
    sourcemapPathTransform: (relativeSourcePath) =>
      relativeSourcePath.replace(/^\.\.\//, `decky://decky/plugin/${encodeURIComponent(manifest.name)}/`),
    exports: "default",
  },
};
