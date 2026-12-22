# Własna paleta na pulpicie

Każda zmiana w **Wyglądzie** działa od razu w całej aplikacji i sama zapisuje się na koncie. Miniatura na górze pokazuje ją bez zamykania ustawień. Zapis pobiera świeżą sekcję wyglądu i zmienia w niej tylko to, co ustawiono tutaj, więc zmiany z innych urządzeń zostają. API zastępuje całą sekcję i pozostaje możliwa równoczesna zmiana między GET i PUT. **Przywróć domyślne** na końcu wraca do Midnight, wyłącza tapetę i **Ogranicz animacje**, a zapisany obraz i własną paletę zostawia.

Konto ma jedną własną paletę. Powstaje, gdy pod **Pełna paleta** zmienisz kolor gotowego motywu, i dostaje kafelek za gotowymi. Następna zastąpi poprzednią, a aplikacja najpierw o to zapyta. Kolor wybierzesz w próbniku albo wpiszesz jako `#` i sześć cyfr szesnastkowych, z opcjonalnymi dwiema na krycie. Akcent pozostaje nieprzezroczysty. Tam też zmienisz nazwę palety i użyjesz **Usuń własny motyw**.

**Edytuj CSS** otwiera pole na pojedynczy blok `:root` z nazwami zmiennych z [rejestru WWW](../../web/src/stellarr/design/themes.ts). Przykładowy fragment zmienia tło i akcent.

```css
:root {
  --palette-background-primary: #152f39;
  --palette-accent: #38bcbe;
}
```

**Zapisz** odtwarza brakujące kolory z palety bazowej. Tekst wraz z kodowaniem JSON może zająć do 4096 bajtów. Klient odczytuje wyłącznie deklaracje znanych kolorów. Nie uruchamia arkuszy, skryptów ani zapytań pod wskazane adresy. Zmiana koloru w palecie zastępuje źródło CSS pełnym zestawem deklaracji.

**Zapisz do pliku** zapisuje paletę z akcentem jako `.stellarr-theme.json`, bez źródła CSS i ustawień czytelności. Przełącznik **Tapeta w pliku** dołącza obraz z konta razem z przyciemnieniem i rozmyciem. **Wczytaj z pliku** przyjmuje plik do 12 MiB. O tapetę z pliku aplikacja pyta osobno, bo obraz trafia na konto i zastępuje poprzedni. Natywny interfejs korzysta z 16 wspólnych kolorów, więc część z 18 ról widać tylko w palecie i w pliku.

## Weryfikacja z katalogu desktop

```sh
cargo test --locked -p stellarr-client -p stellarr-demo appearance
cargo test --locked -p stellarr-client --test real_api native_settings -- --ignored
STELLARR_PREVIEW_DIR="$(mktemp -d)" cargo test --locked -p stellarr-demo preview_appearance -- --ignored
cargo test --locked -p stellarr-demo measure_appearance -- --ignored --nocapture
```

Test `native_settings` wymaga lokalnej kompilacji API według [README](../README.md). Używa jednorazowego konta. Test pomiarowy zapisuje polecenia rysowania 100 klatek przy 1280 × 800 i 1000 wiadomościach. Zmienia kolejność wariantów w 11 parach. Porównuje Midnight z własną kopią Harbor w tej samej kompilacji. Nie mierzy pracy GPU ani startu aplikacji.
