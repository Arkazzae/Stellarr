import { describe, expect, it } from "vitest";

import { selectPolish } from "../../test/locale";
import { categoryLabel, playersLabel } from "./library";

selectPolish();

describe("playersLabel", () => {
  it.each([
    [2, 8, "2–8"],
    [2, 2, "2"],
    [null, 8, "do 8"],
    [3, null, "od 3"],
    [undefined, undefined, null],
  ] as const)("says %s to %s players as %s", (min, max, said) => {
    expect(playersLabel(min, max)).toBe(said);
  });
});

describe("categoryLabel", () => {
  it("names a category in the picker's words, and an unknown one as it is", () => {
    expect(categoryLabel("media")).toBe("Filmy i muzyka");
    expect(categoryLabel("arcade")).toBe("arcade");
  });
});
