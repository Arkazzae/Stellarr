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

## Motywy z BetterDiscord

**Przenieś motyw** czyta plik `.theme.css`, bezpośredni link, stronę motywu w BetterDiscord albo repozytorium GitHuba. Można też wpisać nazwę i wybrać z wyników. Z motywu trafiają do Stellarr kolory, akcent i, za osobną zgodą, tapeta. Okno pokazuje podgląd, listę tego, co przeniesiono i pominięto, a nic się nie zmienia przed **Zastosuj**.

Arkusze motywu są czytane, ale nigdy uruchamiane. Razem z importowanymi mogą mieć do 4 MiB, a ich wczytanie trwa najwyżej 25 sekund. Klient WWW pobiera je przez serwer Stellarr, a pulpit bezpośrednio, więc serwis z motywem widzi adres IP tej osoby. Zapytania idą tylko przez HTTPS pod publiczne adresy, bez ciasteczek i danych konta, z pominięciem systemowego proxy. Tapeta jest pobierana po **Zastosuj** i tylko gdy ją włączono, zapisuje się na koncie i zastępuje poprzednią.

## Weryfikacja z katalogu desktop

```sh
cargo test --locked -p stellarr-client -p stellarr-demo appearance
cargo test --locked -p stellarr-client --test real_api native_settings -- --ignored
STELLARR_PREVIEW_DIR="$(mktemp -d)" cargo test --locked -p stellarr-demo preview_appearance -- --ignored
cargo test --locked -p stellarr-demo measure_appearance -- --ignored --nocapture
```

Test `native_settings` wymaga lokalnej kompilacji API według [DEVELOPMENT.md](../DEVELOPMENT.md#test-against-the-repositorys-api). Używa jednorazowego konta. Test pomiarowy zapisuje polecenia rysowania 100 klatek przy 1280 × 800 i 1000 wiadomościach. Zmienia kolejność wariantów w 11 parach. Porównuje Midnight z własną kopią Harbor w tej samej kompilacji. Nie mierzy pracy GPU ani startu aplikacji.
