import { createContext, useCallback, useContext, useMemo, useRef, useState, type ReactNode } from "react";

/** Which change is running on the page: the backend refuses a second one (`busy`), so the buttons wait. */
export interface Busy {
  /** The name of the running change (`mako-install`, `download`, `update-all`, ...); `null` when none. */
  current: string | null;
  /** Runs `work` as the one change in progress; resolves with its value. */
  run: <T>(name: string, work: () => Promise<T>) => Promise<T>;
}

const BusyContext = createContext<Busy | null>(null);

export function BusyProvider({ children }: { children: ReactNode }) {
  const [current, setCurrent] = useState<string | null>(null);
  const running = useRef<string | null>(null);
  const run = useCallback(async <T,>(name: string, work: () => Promise<T>): Promise<T> => {
    running.current = name;
    setCurrent(name);
    try {
      return await work();
    } finally {
      running.current = null;
      setCurrent(null);
    }
  }, []);
  const value = useMemo<Busy>(() => ({ current, run }), [current, run]);
  return <BusyContext.Provider value={value}>{children}</BusyContext.Provider>;
}

/** The shared busy flag of the page. */
export function useBusy(): Busy {
  const busy = useContext(BusyContext);
  if (!busy) throw new Error("useBusy() needs a <BusyProvider>");
  return busy;
}
