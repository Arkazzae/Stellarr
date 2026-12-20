# Stellarr Desktop na gałęzi dev

**Stan kodu z 20 grudnia 2026 r.** Dokument opisuje [7c770f3fd](https://github.com/Arkazzae/Stellarr/commit/7c770f3fdd76763be18df2fa4f140698b3174097). Trwają prace po [wydaniu 0.3.0](releases/0.3.0.md). Klient dla Windows i Linuksa (AppImage) korzysta z Rust, winit i wgpu, bez WebView. SSO może otworzyć przeglądarkę systemową. [Porównanie z WWW](docs/parity.md) zawiera starszą macierz ekranów i późniejsze porównania na wspólnych danych. Nadal brakuje pełnej zgodności obsługi i wyglądu.

## Nawigacja i czat

- Sekcje łączą kanały tekstowe i głosowe. Widać uczestników i wyciszenie. Można przeciągać sekcje, przenosić kanały między sekcjami, dołączać do rozmów i z odpowiednimi uprawnieniami przenosić inne osoby. Aplikacja zaznacza miejsce upuszczenia. WWW przesuwa także sąsiednie wiersze. Z klawiatury kolejność nadal zmienia się w ustawieniach. Pozostają przewijanie przy krawędzi, obsługa przeciągania klawiaturą, komunikaty czytnika ekranu i własne ikony serwerów.
- [Obsługa nawigacji](crates/client/src/worker/navigation.rs) stosuje zmiany nazwy serwera i kolejności znanych kanałów oraz sekcji bez ponownego pobierania historii. Po zmianie dostępu lub wznowieniu połączenia klient sprawdza aktualny układ. Utrata kanału tekstowego powoduje przebudowę subskrypcji i usunięcie niedostępnej historii z pamięci podręcznej. Szkice kanałowe wracają tylko dla zachowanych identyfikatorów w obrębie tego samego konta i serwera.
- Karty linków reagują na `MessageEmbedsUpdated`. Klient sprawdza kanał, wiadomość i adres po edycji, zachowuje pozycję czytania i po rozłączeniu odświeża widoczną historię. Miniatury pochodzą z zasobów serwera. Karty są statyczne, ukryte przy spoilerach, a otwarcie adresu wymaga potwierdzenia. Zwarty edytor dostosowuje przyciski do szerokości okna i sterowania dotykowego. Menu wiadomości pozostaje dostępne obok wąskiej karty.
- Historia ma okno do 1000 wpisów. Sprawdzić starsze nieprzeczytane wiadomości, skoki do wyników wyszukiwania, wątki na pełną szerokość i tekst dwukierunkowy. Po tym punkcie kontrolnym dodano [wyszukiwarkę GIF-ów w kanałach](docs/gifs.md) z obsługą ustawienia prywatności GIPHY. Nadal brakuje pisania bezpośrednio w karcie osoby. Karta otwiera osobną rozmowę.

## Konto i prywatność

- Ustawienie autostartu dotyczy konkretnej instalacji i użytkownika systemu. Windows korzysta z wpisu Run w HKCU, Linux z XDG Autostart. Sprawdzić ponowne logowanie, zmianę położenia AppImage i dwie instalacje. Pozostają testy [kluczy dostępu](docs/passkeys.md) na urządzeniach, powrotu z SSO, łączenia kont i tłumaczeń poza ekranami logowania oraz wyglądu.
- Po `EncryptionAccountChanged` klient porównuje tożsamość, urządzenie i kopię odzyskiwania. Błąd albo przekroczenie 500 ms od rozpoczęcia sprawdzania blokuje rozmowę. Osobne połączenie głosowe natychmiast zatrzymuje szyfrowane media. Rozłączenie usuwa z pamięci klucze rozmowy, odszyfrowane dane i prywatne szkice. Po powrocie trzeba ponownie odblokować rozmowę i świadomie wznowić połączenie.
- DM obsługuje do dziesięciu plików. Podgląd zaszyfrowanego obrazu działa w pamięci, poza wspólną pamięcią podręczną. Po utracie potwierdzenia ostatniej wysyłki ręczne ponowienie sprawdza stan ochrony i wykorzystuje te same przesłane pliki oraz zaszyfrowaną kopertę. Zmiana pliku na dysku wymaga ponownego wyboru. Najpierw sprawdzić, czy wiadomość dotarła. [Zasady ochrony DM i testy](docs/direct-security.md) opisują też zachowanie po zmianie urządzenia.
- Pobrane pliki pozostają po wylogowaniu. Ustawienie `STELLARR_CACHE_DIR` włącza zapis jawnej historii kanałów na dysku. [Instrukcja klienta](README.md#history-synchronization-and-privacy) opisuje zakres zapisu.

## Powiadomienia, terminy i polecenia

Dzwonek pokazuje do 99 nieprzeczytanych wpisów. Zaproszenia są widoczne na każdym serwerze. W skrzynce wybierz **Wszystkie zaplanowane wiadomości**, aby zarządzać kolejką swojego konta ze wszystkich serwerów i rozmów. Lista kanału i zegar w DM zachowują własny zakres. Nie można planować wysyłki do szyfrowanej rozmowy.

[Obsługa zdarzeń](crates/client/src/live.rs) grupuje zmiany przez 120 ms. Odświeża licznik i otwarte widoki skrzynki, kolejek, wydarzeń i zapisów, poleceń botów, podpowiedzi oraz emoji. Po wznowieniu połączenia klient ponownie pobiera dane. Edytor i potwierdzenie pozostają otwarte. Wynik polecenia jest śledzony do zamknięcia okna. Sprawdzenie wersji przed zapisem wydarzenia lub zmianą pozycji kolejki konta nie wyklucza równoczesnej zmiany na serwerze. Zobacz [instrukcję i testy kolejki](docs/live-agenda.md).

**W kodzie 7c770f3fd brakuje** powiadomień systemowych i bezpośredniej obsługi `SoundboardChanged`, `VoiceActivityChanged` oraz `ActivityRoomUpdate`. Odtwarzanie dźwięków działa już przez `SoundboardPlayed` i `JoinSoundPlayed`. Sprawdzić wyciszenia i nieaktywne okno, cofnięcie instalacji [bota](docs/bots.md) oraz wznowienie [aktywności](docs/activities.md). Klient obsługuje zgodne quizy natywne. Nie wykonuje pobranego HTML ani JavaScriptu. W administracji pozostają import z Discorda i testy zmian uprawnień przy otwartym formularzu.

## Głos i obraz

Kamerę i ekran można nadawać równocześnie i zatrzymywać osobno. Widok rozmowy pokazuje do sześciu kafelków na stronie, pozwala wyróżnić osobę lub ekran i przejść na pełny ekran. Aby słuchać dźwięku udostępnianego ekranu, wyróżnij jego kafelek i włącz **Dźwięk ekranu**. Zamknięcie panelu lub wyciszenie mikrofonu nie zatrzymuje nadawania. Użyj **STOP**.

Wideo wymaga odpowiedniej kompilacji FFmpeg. Nadal brakuje TURN i awaryjnego TCP. Według [instrukcji multimediów](docs/media.md) sprawdzić na sprzęcie Windows i Linuksa jednoczesne przechwytywanie, zmianę urządzeń, echo, WASAPI, portal Wayland i PipeWire. Porównać rozmowę z WWW, zatrzymanie po utracie klucza oraz przejścia między stronami przy kilku nadawcach. Dźwięk systemowy może ujawnić głosy rozmówców i powiadomienia innych aplikacji.

## Wyniki i dalsze sprawdzanie

- [CI dla 5b55827e](https://github.com/Arkazzae/Stellarr/actions/runs/50636926022) zakończyło się powodzeniem dla Windows, Ubuntu i chat-api.
- W [CI dla a025b416](https://github.com/Arkazzae/Stellarr/actions/runs/50637946805) zadanie chat-api zaliczyło 19 z 19 testów `real_api`. Od lokalnego POST do aktualizacji migawki po 3 próbach rozgrzewkowych i 40 pomiarach uzyskano p50 2,822 ms, p95 4,441 ms i maksimum 5,981 ms. Pomiar obejmuje połączenie lokalne.
- Dla [7c770f3fd](https://github.com/Arkazzae/Stellarr/actions/runs/50638340906) podczas sporządzania notatki trwało oczekiwanie na wynik CI. Lokalnie przeszło 10 testów `wire`. Dwie sesje z jednorazową bazą sprawdziły m.in. kolejkę innego serwera, odrzucenie wysyłki nieaktualnej wersji i anulowanie. Osobny test objął zaproszenie z innego serwera. Testy scen i połączeń lokalnych nie potwierdzają działania sprzętu.
- Wcześniejszą regresję przewijania usunięto w [22e234a61](https://github.com/Arkazzae/Stellarr/commit/22e234a61). Na Apple M5 w trybie release w 15 parach po 120 klatek mediana czasu zapisu poleceń rysowania na CPU wyniosła 58,626 µs dla 0.3.0, 64,719 µs dla wcześniejszego dev i 30,901 µs po poprawce. Wszystkie pary wykazały poprawę.
- Sceny [61cf7896 i c0c0c56d](https://github.com/Arkazzae/Stellarr/compare/61cf7896...c0c0c56d) porównano na macOS z Rust 1.100.0 i wspólnymi bibliotekami UI i klienta. Wykonano 9 par prób w zmiennej kolejności, po 5 rozgrzewek i 23 pomiary w procesie. Przy 100 kartach na 1000 wiadomości ponowny skład kosztował około 76 µs więcej, a zmiana jednej karty około 9 µs więcej. Mediany zmian w parach wyniosły odpowiednio +22,30% i +54,34%, a dla zapisu poleceń rysowania kart −11,34%. Przy 10 000 zwykłych wierszy przygotowanie zmieniło się o −0,73%, ponowny skład o −0,53%. Baza pokazywała prostą etykietę. Te pomiary CPU nie określają liczby klatek na sekundę.

Z katalogu `desktop/` uruchomić poniższe kontrole, a następnie [testy z lokalnym API i test okna](README.md#checks-and-snapshots) oraz [pomiary](README.md#measuring-performance). Zestawy oznaczone `ignored` wymagają osobnego uruchomienia. Używać jednorazowych danych. Przy wynikach zapisać rewizję, system, sprzęt i parametry próby.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test --locked -p stellarr-client --test wire
```
