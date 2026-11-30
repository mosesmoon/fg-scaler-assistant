import { describe, expect, it } from "vitest";
import { makoShaderCatalogue } from "../dev-fixtures/mako";
import { chainChanged, noShaderEdits, paramChanges, shaderChangeCount, withChain, withParam, type ShadersDto } from "./shaders";

const shaders: ShadersDto = {
  available: true,
  catalogue: makoShaderCatalogue,
  enabled: ["vibrance", "clarity"],
  values: { makoShader_vibrance_Vibrance_0: "0.35" },
  conf_path: null,
};
const vibrance = "makoShader_vibrance_Vibrance_0";

describe("staged shader edits", () => {
  it("has no change at first", () => {
    expect(shaderChangeCount(shaders, noShaderEdits)).toBe(0);
    expect(chainChanged(shaders, noShaderEdits)).toBe(false);
  });

  it("counts effects switched on or off and a changed order once", () => {
    expect(shaderChangeCount(shaders, withChain(shaders, noShaderEdits, ["vibrance", "clarity", "noir"]))).toBe(1);
    expect(shaderChangeCount(shaders, withChain(shaders, noShaderEdits, ["clarity", "vibrance"]))).toBe(1);
    expect(shaderChangeCount(shaders, withChain(shaders, noShaderEdits, ["noir"]))).toBe(3);
  });

  it("drops a chain equal to the written one", () => {
    const changed = withChain(shaders, noShaderEdits, ["clarity", "vibrance"]);
    expect(withChain(shaders, changed, ["vibrance", "clarity"])).toEqual(noShaderEdits);
  });

  it("keeps a parameter edit only while it differs from the written value", () => {
    const edited = withParam(shaders, noShaderEdits, vibrance, 0.5);
    expect(paramChanges(shaders, edited)).toEqual({ [vibrance]: 0.5 });
    expect(withParam(shaders, edited, vibrance, 0.35).params).toEqual({});
  });

  it("stages a reset as null, and a reset of a value that is already the default as nothing", () => {
    expect(paramChanges(shaders, withParam(shaders, noShaderEdits, vibrance, null))).toEqual({ [vibrance]: null });
    const other = "makoShader_vibrance_VibranceRGBBalance_0";
    expect(withParam(shaders, noShaderEdits, other, null).params).toEqual({});
  });
});
