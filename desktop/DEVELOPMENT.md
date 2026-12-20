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
- Na Apple M5 w trybie release porównano 0.3.0 (`707782ea`), wcześniejszy dev (`d55b8c62`) i kod `d16defdad` ze zmianami `3e0ff7db`, `13020382`, `f10c307b` i `d7c73455`. W sześciu parach ze zmianą kolejności mediana zmian względem 0.3.0 wyniosła −37,5% dla przewijania z obsługą czasu i zapisem poleceń rysowania na CPU. Przy 10 000 wierszy przygotowanie sceny demonstracyjnej zajęło o 44,9% mniej czasu, a ponowny skład o 27,9% mniej. Część oszczędności przy przygotowaniu dotyczy tylko generowania przykładowych wiadomości.
- Przy pełnym i przyrostowym rysowaniu na CPU wyniki zmieniały się w obu kierunkach. Dla 1280 × 720 mediany zmian wyniosły odpowiednio +4,0% i +4,2%, dla 1920 × 1080 odpowiednio +3,8% i −4,7%. W osobnym teście osiem klatek z Metal zgadzało się piksel po pikselu z obrazem z CPU. Pomiary CPU nie obejmują prezentacji klatek.
- W [kolejnym pomiarze migawek](docs/engine-performance.md#connected-workload-after-caption-and-snapshot-changes) sprawdzono zmiany `a6eacbce` i `770f4af3` nałożone na `d8c8bc62`. Dla każdej z dwóch wersji odniesienia wykonano osiem par prób. Pierwsze przygotowanie 1000 wiadomości zajęło o 38,2% mniej czasu niż w `d8c8bc62` dla zwykłego tekstu i o 39,0% mniej dla 100 linków. Względem 0.3.0 było to odpowiednio −25,7% i −10,5%. Dla linków scalenie niezmienionej migawki zajęło o 9,0% mniej czasu niż w 0.3.0, a po jednej edycji o 6,2% mniej. Próby z dostawcą GIF działały bez sieci i dekodowania obrazów.
- Rozrzut wyników pozostał duży. Dla zwykłego tekstu p95 scalenia niezmienionej migawki wzrosło z 13,6 do 20,7 µs względem 0.3.0. Samo wywołanie `tick` bez dostawcy zajmowało około 4 ns zamiast poniżej 1 ns. Zapis przewijanej rozmowy na CPU był szybszy niż w 0.3.0, lecz względem `d8c8bc62` mediana zmian dla zwykłego tekstu wyniosła +3,6%.

Z katalogu `desktop/` uruchomić poniższe kontrole, a następnie [testy z lokalnym API i test okna](README.md#checks-and-snapshots) oraz [pomiary](README.md#measuring-performance). Zestawy oznaczone `ignored` wymagają osobnego uruchomienia. Używać jednorazowych danych. Przy wynikach zapisać rewizję, system, sprzęt i parametry próby.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test --locked -p stellarr-client --test wire
```
