import type { ReactNode } from "react";
import { api, I18nProvider, ThemeProvider } from "@fgsa/ui";
import { ClientProvider } from "../client";
import { createDevTransport, type DevOptions } from "../dev-fixture";
import { devStatus, type AppStatus } from "../platform";

/** A dev transport with no delays, for tests. */
export function testTransport(options: DevOptions = {}): api.MockTransport {
  return createDevTransport({ scanDelayMs: 0, ...options });
}

/** The status the Rust side would report on a normal start. */
export const testStatus: AppStatus = { ...devStatus, version: "test" };

/** Wraps hooks and components in the client and the language (English unless told otherwise). */
export function clientWrapper(transport: api.Transport, language: "en" | "zh-TW" = "en") {
  return function Wrapper({ children }: { children: ReactNode }) {
    return (
      <ClientProvider transport={transport}>
        <I18nProvider language={language}>
          <ThemeProvider theme="dark">{children}</ThemeProvider>
        </I18nProvider>
      </ClientProvider>
    );
  };
}

/** The methods a mock transport was called with, in order. */
export function methodsCalled(transport: api.MockTransport): string[] {
  return transport.calls.map((call) => call.method);
}

/** A promise that settles when told to (to hold a call open in a test). */
export function deferred<T = void>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}
