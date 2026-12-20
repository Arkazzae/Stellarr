# Własna paleta na pulpicie

W **Wyglądzie** wybierz paletę i **Kopiuj**. Powstanie szkic w miejscu jednej własnej palety. Aby wrócić do zapisanej palety, wybierz ją w sekcji **Moja paleta**, a następnie **Edytuj**. Tab i Shift+Tab przenoszą fokus między polami. Wpisz lub wklej sześć cyfr szesnastkowych, opcjonalnie dwie kolejne dla krycia. Akcent pozostaje nieprzezroczysty.

Pole **Kolory CSS** przyjmuje pojedynczy blok `:root` z nazwami zmiennych z [rejestru WWW](../../web/src/stellarr/design/themes.ts). Przykładowy fragment zmienia tło i akcent.

```css
:root {
  --palette-background-primary: #152f39;
  --palette-accent: #38bcbe;
}
```

**Zastosuj** lub Ctrl+Enter (na Macu Cmd+Enter) odtwarza brakujące kolory z palety bazowej i otwiera ciemny podgląd. Tekst wraz z kodowaniem JSON może zająć do 4096 bajtów. Klient odczytuje wyłącznie deklaracje znanych kolorów. Nie uruchamia arkuszy, skryptów ani zapytań pod wskazane adresy. Ręczna zmiana koloru zastępuje źródło CSS pełnym zestawem deklaracji.

**Zapisz** zapisuje wygląd na koncie. Esc cofa podgląd. **Domyślne** przywraca Midnight, zachowując własną paletę. Zapis pobiera świeżą sekcję wyglądu i odrzuca modyfikację własnej palety zmienionej w międzyczasie na innym urządzeniu. API zastępuje całą sekcję i pozostaje możliwa równoczesna zmiana między GET i PUT.

**Import** odczytuje plik `.stellarr-theme.json` do 12 MiB. Osadzony PNG, JPEG lub WebP do 8 MiB i 4096 × 4096 pikseli można wyświetlić podczas tej sesji. Zapis synchronizuje przyciemnienie i rozmycie, obraz pozostaje w pamięci. **Eksport** zapisuje samą paletę z akcentem i metadanymi pod nową nazwą. Nie dołącza tapety, deklaracji CSS ani ustawień czytelności. Brakuje konwersji BetterDiscord. Natywny interfejs korzysta z 16 wspólnych kolorów, więc część z 18 ról jest dostępna tylko w edytorze i pliku.

## Weryfikacja z katalogu desktop

```sh
cargo test --locked -p stellarr-client -p stellarr-demo appearance
cargo test --locked -p stellarr-client --test real_api native_settings -- --ignored
STELLARR_PREVIEW_DIR="$(mktemp -d)" cargo test --locked -p stellarr-demo preview_appearance -- --ignored
cargo test --locked -p stellarr-demo measure_appearance -- --ignored --nocapture
```

Test `native_settings` wymaga lokalnej kompilacji API według [README](../README.md). Używa jednorazowego konta. Test pomiarowy zapisuje polecenia rysowania 100 klatek przy 1280 × 800 i 1000 wiadomościach. Zmienia kolejność wariantów w 11 parach. Porównuje Midnight z własną kopią Harbor w tej samej kompilacji. Nie mierzy pracy GPU ani startu aplikacji.
