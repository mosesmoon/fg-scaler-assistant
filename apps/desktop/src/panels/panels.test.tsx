import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { I18nProvider } from "@fgsa/ui";
import { fixtureGame } from "../dev-fixture";
import { DetailsPanel, LogsPanel, MakoPanel, UpscalePanel, type PanelProps } from "./index";

const panels: Array<[string, (props: PanelProps) => React.JSX.Element, RegExp, RegExp]> = [
  ["upscale", UpscalePanel, /^Upscaling$/, /^升頻$/],
  ["mako", MakoPanel, /^MAKO settings$/, /^MAKO 設定$/],
  ["details", DetailsPanel, /^Details$/, /^詳細資料$/],
  ["logs", LogsPanel, /^Logs$/, /^記錄$/],
];

describe("the placeholder panels of the game card", () => {
  it.each(panels)("%s renders an empty state named from its own area, in both languages", (area, Panel, en, zh) => {
    const game = fixtureGame("steam:1", "Game One");
    const onChanged = vi.fn();
    const { unmount } = render(
      <I18nProvider language="en">
        <Panel game={game} onChanged={onChanged} />
      </I18nProvider>,
    );
    expect(screen.getByTestId(`panel-${area}`)).toHaveAttribute("data-game", "steam:1");
    expect(screen.getByRole("heading")).toHaveTextContent(en);
    unmount();
    render(
      <I18nProvider language="zh-TW">
        <Panel game={game} onChanged={onChanged} />
      </I18nProvider>,
    );
    expect(screen.getByRole("heading")).toHaveTextContent(zh);
    expect(onChanged).not.toHaveBeenCalled();
  });
});
