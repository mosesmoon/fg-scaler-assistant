import { definePlugin } from "@decky/api";
import { ThemeProvider, Button } from "@fgsa/ui";

export default definePlugin(() => ({
  name: "FG-Scaler Assistant",
  content: (
    <ThemeProvider theme="dark" density="decky">
      <Button>hi</Button>
    </ThemeProvider>
  ),
  icon: <span>FG</span>,
}));
