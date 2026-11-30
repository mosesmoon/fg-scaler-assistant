import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@fgsa/ui/fonts.css";
import "@fgsa/ui/theme.css";
import "../app.css";
import { OverlayApp } from "./OverlayApp";
import { selectOverlayBridge } from "./bridge";

const container = document.getElementById("root");
if (container) {
  createRoot(container).render(
    <StrictMode>
      <OverlayApp bridge={selectOverlayBridge()} />
    </StrictMode>,
  );
}
