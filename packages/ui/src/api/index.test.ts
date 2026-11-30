import { describe, expect, it } from "vitest";
import { api } from "../index";

describe("the api namespace of @fgsa/ui", () => {
  it("exports the client, the mock transport and the method table", async () => {
    expect(typeof api.createClient).toBe("function");
    expect(typeof api.mockTransport).toBe("function");
    expect(typeof api.createLineTransport).toBe("function");
    expect(api.methodInfo["games.scan"].longRunning).toBe(true);
    const client = api.createClient(api.mockTransport({ "app.info": () => ({ version: "1", state_path: "/s", methods: 1 }) }));
    await expect(client.call("app.info")).resolves.toMatchObject({ version: "1" });
  });
});
