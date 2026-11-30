import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { I18nProvider, OverlayCard, ThemeProvider, detectLanguage, useI18n } from "@fgsa/ui";
import { sharedLanguage } from "../language-share";
import { lookupMessage } from "../messages";
import type { OverlayBridge } from "./bridge";
import { overlayItems, type OverlayPayload } from "./lines";

interface Shown {
  payload: OverlayPayload;
  /** A new number for every card, so a replacement restarts the countdown. */
  generation: number;
}

function Card({ shown, bridge }: { shown: Shown; bridge: OverlayBridge }) {
  const { language } = useI18n();
  const { payload } = shown;
  const items = useMemo(() => overlayItems(payload, language), [payload, language]);
  const stage = useRef<HTMLDivElement>(null);
  // The card is measured once it is drawn; the window is sized, placed and shown only then.
  useLayoutEffect(() => {
    const card = stage.current?.firstElementChild;
    const height = card instanceof HTMLElement ? card.getBoundingClientRect().height : 0;
    void bridge.ready(height);
  }, [bridge, shown.generation, items]);
  return (
    <div ref={stage} className="fgsa-overlay-stage">
      <OverlayCard
        key={shown.generation}
        game={payload.title}
        items={items}
        variant={payload.tone}
        durationMs={payload.seconds * 1000}
        {...(payload.tone === "warning" ? { appName: lookupMessage(language, "overlay.warningTitle") ?? "" } : {})}
        onDone={() => void bridge.close()}
      />
    </div>
  );
}

/**
 * The game-start card in its own window. It has no buttons (the window is click-through and never
 * takes the focus): it asks the Rust side for its payload, draws `OverlayCard`, reports its
 * height and closes the window when the countdown ends.
 */
export function OverlayApp({ bridge }: { bridge: OverlayBridge }) {
  const [shown, setShown] = useState<Shown | null>(null);
  const counter = useRef(0);

  useEffect(() => {
    let alive = true;
    const show = (payload: OverlayPayload) => {
      if (!alive) return;
      counter.current += 1;
      setShown({ payload, generation: counter.current });
    };
    void bridge.getPayload().then((payload) => {
      if (payload) show(payload);
    });
    const stop = bridge.onPayload(show);
    return () => {
      alive = false;
      void stop.then((unlisten) => unlisten());
    };
  }, [bridge]);

  const language = sharedLanguage() ?? detectLanguage();
  return (
    <I18nProvider language={language}>
      <ThemeProvider theme="dark">{shown ? <Card shown={shown} bridge={bridge} /> : null}</ThemeProvider>
    </I18nProvider>
  );
}
