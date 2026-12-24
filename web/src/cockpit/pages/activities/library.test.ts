import { describe, expect, it } from "vitest";

import { selectPolish } from "../../test/locale";
import { categoryLabel, permissionLabel, permissionShort, playersLabel } from "./library";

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

describe("permissionLabel", () => {
  it.each([
    [
      "input.keyboardLock",
      "Oddawanie aktywności wszystkich klawiszy na pełnym ekranie, także skrótów przeglądarki i Esc (przytrzymanie Esc kończy " +
        "pełny ekran), oraz pytanie przed zamknięciem karty w trakcie gry",
      "Blokada klawiatury",
    ],
    ["input.pointerLock", "Przechwytywanie wskaźnika myszy po kliknięciu w aktywności. Esc zawsze go zwalnia", "Blokada wskaźnika"],
    ["clipboard.write", "Kopiowanie do schowka po kliknięciu w aktywności, bez odczytu schowka", "Schowek"],
    ["display.wakeLock", "Utrzymywanie włączonego ekranu, gdy aktywność jest widoczna", "Ekran włączony"],
    [
      "storage.shared",
      "Wspólne dane: zapisuje dane i pliki widoczne dla wszystkich na tej instancji albo na kanale, na którym działa, " +
        "oraz własne dane każdej osoby, widoczne tylko dla niej",
      "Wspólne dane",
    ],
  ])("names %s for the owner's review and for the table", (name, sentence, short) => {
    expect(permissionLabel(name)).toBe(sentence);
    expect(permissionShort(name)).toBe(short);
  });
});
