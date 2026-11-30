import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@fgsa/ui/fonts.css";
import "@fgsa/ui/theme.css";
import "./app.css";
import { App } from "./App";
import { getAppStatus } from "./platform";
import { selectTransport } from "./transport";

async function main() {
  const transport = selectTransport();
  // The event listener must be installed before the first call so no progress event is missed.
  await transport.ready;
  const status = await getAppStatus();
  const container = document.getElementById("root");
  if (!container) throw new Error("#root is missing");
  createRoot(container).render(
    <StrictMode>
      <App transport={transport} status={status} />
    </StrictMode>,
  );
}

void main();
