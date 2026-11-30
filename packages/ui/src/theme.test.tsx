import { act, render, screen } from "@testing-library/react";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Dialog } from "./components/Dialog";
import { Portal, ThemeProvider, resolveTheme, useResolvedTheme, useTheme } from "./theme";
import { colors } from "./tokens";

type Listener = () => void;

function mockMatchMedia(initialDark: boolean) {
  let dark = initialDark;
  const listeners = new Set<Listener>();
  const query = {
    get matches() {
      return dark;
    },
    media: "(prefers-color-scheme: dark)",
    addEventListener: (_: string, l: Listener) => listeners.add(l),
    removeEventListener: (_: string, l: Listener) => listeners.delete(l),
  };
  window.matchMedia = vi.fn(() => query) as unknown as typeof window.matchMedia;
  return {
    set(next: boolean) {
      dark = next;
      listeners.forEach((l) => l());
    },
  };
}

afterEach(() => {
  // @ts-expect-error restore jsdom's lack of matchMedia
  delete window.matchMedia;
});

describe("resolveTheme", () => {
  it("passes dark and light through and resolves auto from the system", () => {
    expect(resolveTheme("dark", false)).toBe("dark");
    expect(resolveTheme("light", true)).toBe("light");
    expect(resolveTheme("auto", true)).toBe("dark");
    expect(resolveTheme("auto", false)).toBe("light");
  });
});

describe("ThemeProvider", () => {
  it("renders the wrapper with data-fgsa-theme", () => {
    render(
      <ThemeProvider theme="light" data-testid="root">
        x
      </ThemeProvider>,
    );
    const root = screen.getByTestId("root");
    expect(root).toHaveClass("fgsa-root");
    expect(root).toHaveAttribute("data-fgsa-theme", "light");
  });

  it("follows prefers-color-scheme for auto, live", () => {
    const media = mockMatchMedia(false);
    render(
      <ThemeProvider theme="auto" data-testid="root">
        x
      </ThemeProvider>,
    );
    expect(screen.getByTestId("root")).toHaveAttribute("data-fgsa-theme", "light");
    act(() => media.set(true));
    expect(screen.getByTestId("root")).toHaveAttribute("data-fgsa-theme", "dark");
  });

  it("ignores the system when dark or light is forced", () => {
    mockMatchMedia(true);
    render(
      <ThemeProvider theme="light" data-testid="root">
        x
      </ThemeProvider>,
    );
    expect(screen.getByTestId("root")).toHaveAttribute("data-fgsa-theme", "light");
  });

  it("falls back to dark when matchMedia is missing", () => {
    function Probe() {
      return <span>{useResolvedTheme("auto")}</span>;
    }
    render(<Probe />);
    expect(screen.getByText("dark")).toBeInTheDocument();
  });

  it("supports the Decky density and backdrop modifiers as classes", () => {
    render(
      <ThemeProvider theme="dark" density="decky" backdrop data-testid="root">
        x
      </ThemeProvider>,
    );
    expect(screen.getByTestId("root")).toHaveClass("fgsa-root--decky", "fgsa-root--backdrop");
  });

  it("exposes the resolved theme to children and portals", () => {
    function Probe() {
      return <span data-testid="probe">{useTheme()}</span>;
    }
    render(
      <ThemeProvider theme="light">
        <Probe />
        <Portal>
          <span data-testid="in-portal">p</span>
        </Portal>
      </ThemeProvider>,
    );
    expect(screen.getByTestId("probe")).toHaveTextContent("light");
    const portalRoot = screen.getByTestId("in-portal").closest(".fgsa-root");
    expect(portalRoot).not.toBeNull();
    expect(portalRoot).toHaveAttribute("data-fgsa-theme", "light");
  });

  it("themes a dialog rendered outside the app root", () => {
    render(
      <ThemeProvider theme="light">
        <Dialog open onClose={() => {}} title="T">
          body
        </Dialog>
      </ThemeProvider>,
    );
    expect(screen.getByRole("dialog").closest(".fgsa-root")).toHaveAttribute("data-fgsa-theme", "light");
  });
});

// ---------- CSS rules ----------

const srcDir = __dirname;

function cssFiles(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return entry.name === "generated" ? [] : cssFiles(path);
    return entry.name.endsWith(".css") ? [path] : [];
  });
}

/** Selectors of every style rule (descending into @media, skipping @keyframes and @font-face bodies). */
function selectorsOf(css: string): string[] {
  const text = css.replace(/\/\*[\s\S]*?\*\//g, "");
  const out: string[] = [];
  function walk(source: string) {
    let i = 0;
    while (i < source.length) {
      const open = source.indexOf("{", i);
      if (open < 0) break;
      const prelude = source.slice(i, open).trim();
      let depth = 1;
      let j = open + 1;
      while (j < source.length && depth > 0) {
        if (source[j] === "{") depth += 1;
        else if (source[j] === "}") depth -= 1;
        j += 1;
      }
      const body = source.slice(open + 1, j - 1);
      if (prelude.startsWith("@")) {
        if (/^@(media|supports|container)/.test(prelude)) walk(body);
      } else if (prelude) {
        out.push(...prelude.split(",").map((s) => s.trim()));
      }
      i = j;
    }
  }
  walk(text);
  return out;
}

describe("CSS scoping", () => {
  const files = cssFiles(srcDir);

  it("finds the stylesheets", () => {
    expect(files.length).toBeGreaterThan(30);
  });

  it("styles only fgsa- classes: no bare element, :root, html or body selectors", () => {
    const offenders: string[] = [];
    for (const file of files) {
      for (const selector of selectorsOf(readFileSync(file, "utf8"))) {
        const ok = selector.includes(".fgsa-") && !/^(:root|html|body|\*)/.test(selector);
        if (!ok) offenders.push(`${file.replace(srcDir, "")}: ${selector}`);
      }
    }
    expect(offenders).toEqual([]);
  });

  it("defines custom properties only on the wrapper class", () => {
    const css = readFileSync(join(srcDir, "theme.css"), "utf8");
    expect(css).not.toMatch(/(^|\n):root\s*\{/);
    expect(css).toMatch(/\.fgsa-root\[data-fgsa-theme="light"\]/);
  });
});

// ---------- tokens.ts stays in step with theme.css ----------

function customProperties(css: string, selector: string): Record<string, string> {
  const start = css.indexOf(`${selector} {`);
  expect(start, selector).toBeGreaterThanOrEqual(0);
  const end = css.indexOf("\n}", start);
  const block = css.slice(start, end);
  const props: Record<string, string> = {};
  for (const match of block.matchAll(/--([\w-]+):\s*([^;]+);/g)) props[match[1] as string] = (match[2] as string).trim().toLowerCase();
  return props;
}

describe("tokens.ts", () => {
  const css = readFileSync(join(srcDir, "theme.css"), "utf8");
  const dark = customProperties(css, ".fgsa-root");
  const light = customProperties(css, '.fgsa-root[data-fgsa-theme="light"]');

  it("has the dark colour roles of theme.css", () => {
    for (const [name, value] of Object.entries(colors.dark)) expect(dark[name], name).toBe(value.toLowerCase());
  });

  it("has the light colour roles of theme.css (or the dark value where light does not override)", () => {
    for (const [name, value] of Object.entries(colors.light)) expect(light[name] ?? dark[name], name).toBe(value.toLowerCase());
  });
});
