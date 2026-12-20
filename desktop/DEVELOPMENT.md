# Stellarr Desktop na gałęzi dev

**Stan z 20 grudnia 2026 r.** Opis obejmuje [420703382](https://github.com/Arkazzae/Stellarr/commit/4207033824466b574ab5581f4e6008447c39b5e0) oraz późniejsze [zmiany wydajności i ich pomiary](https://github.com/Arkazzae/Stellarr/compare/420703382...7de0f6df2). Trwają prace po [wydaniu 0.3.0](releases/0.3.0.md). Klient dla Windows i Linuksa (AppImage) korzysta z Rust, winit i wgpu, bez WebView. SSO może otworzyć przeglądarkę systemową. [Porównanie z WWW](docs/parity.md) zawiera starszą macierz ekranów i późniejsze porównania na wspólnych danych. Nadal brakuje pełnej zgodności obsługi i wyglądu.

## Nawigacja i czat

- Sekcje łączą kanały tekstowe i głosowe. Widać uczestników i wyciszenie. Można przeciągać sekcje, przenosić kanały między sekcjami, dołączać do rozmów i z odpowiednimi uprawnieniami przenosić inne osoby. Aplikacja zaznacza miejsce upuszczenia. WWW przesuwa także sąsiednie wiersze. Z klawiatury kolejność nadal zmienia się w ustawieniach. Pozostają przewijanie przy krawędzi, obsługa przeciągania klawiaturą, komunikaty czytnika ekranu i własne ikony serwerów.
- [Obsługa nawigacji](crates/client/src/worker/navigation.rs) stosuje zmiany nazwy serwera i kolejności znanych kanałów oraz sekcji bez ponownego pobierania historii. Po zmianie dostępu lub wznowieniu połączenia klient sprawdza aktualny układ. Utrata kanału tekstowego powoduje przebudowę subskrypcji i usunięcie niedostępnej historii z pamięci podręcznej. Szkice kanałowe wracają tylko dla zachowanych identyfikatorów w obrębie tego samego konta i serwera.
- Karty linków reagują na `MessageEmbedsUpdated`. Klient sprawdza kanał, wiadomość i adres po edycji, zachowuje pozycję czytania i po rozłączeniu odświeża widoczną historię. Miniatury pochodzą z zasobów serwera. Karty są statyczne, ukryte przy spoilerach, a otwarcie adresu wymaga potwierdzenia. Zwarty edytor dostosowuje przyciski do szerokości okna i sterowania dotykowego. Menu wiadomości pozostaje dostępne obok wąskiej karty.
- Historia ma okno do 1000 wpisów. Sprawdzić starsze nieprzeczytane wiadomości, skoki do wyników wyszukiwania, wątki na pełną szerokość i tekst dwukierunkowy. Nadal brakuje pisania bezpośrednio w karcie osoby. Karta otwiera osobną rozmowę.
- [Wyszukiwarka GIF-ów](docs/gifs.md) działa w kanałach. Wybranie kafelka od razu wysyła link i zachowuje szkic. Własnego dostawcę obsługuje instancja. Przy włączonym GIPHY urządzenie kontaktuje się bezpośrednio z dostawcą, który widzi adres IP i zapytanie. Klient używa osobnego połączenia bez danych sesji Stellarr. Po wyłączeniu GIPHY można świadomie załadować pojedynczy link. Automatyczne pobieranie omija rozmowy prywatne, kod i wiadomości ze znacznikami spoilera.

## Język, wygląd i administracja

- Polski, angielski i niemiecki można wybrać na ekranie logowania i w ustawieniach wyglądu. Po wylogowaniu wraca język ekranu logowania. Tłumaczenia obejmują m.in. rozmowy, kalendarz, moderację, administrację, ustawienia dźwięku i okna plików. [Tabela komunikatów](crates/demo/src/language/errors.rs) obejmuje znane teksty klienta. Nadal mogą pojawić się komunikaty po polsku. Sprawdzić długie podpisy w wąskich oknach oraz daty przy zmianie czasu.
- [Edytor własnej palety](docs/custom-themes.md) pozwala podejrzeć kolory, zapisać je na koncie i wymienić plik motywu. Z CSS odczytuje tylko znane deklaracje kolorów. Obraz tła z pliku pozostaje w pamięci na czas sesji. Eksport pomija tapetę, CSS i ustawienia czytelności. Interfejs wykorzystuje 16 z 18 ról kolorów. Brakuje konwersji BetterDiscord.
- [Import z Discorda](docs/discord-import.md) jest dostępny przy tworzeniu serwera. Serwer Stellarr otrzymuje token bota i sprawdza uprawnienia. Klient maskuje token i nie zapisuje go w ustawieniach. Można wybrać kanały i sekcje, zakres historii oraz wątki. Dopiero potwierdzenie podsumowania rozpoczyna import na nowy prywatny serwer. Po zamknięciu okna zadanie może trwać dalej. Ponowne otwarcie sprawdza ostatnie zadanie konta. Wznowienie i uzupełnienie załączników wymagają ponownego podania tokenu. Odrzucenie nieopublikowanego, nieudanego importu wymaga potwierdzenia.

## Konto i prywatność

- Ustawienie autostartu dotyczy konkretnej instalacji i użytkownika systemu. Windows korzysta z wpisu Run w HKCU, Linux z XDG Autostart. Sprawdzić ponowne logowanie, zmianę położenia AppImage i dwie instalacje. Pozostają testy [kluczy dostępu](docs/passkeys.md) na urządzeniach, powrotu z SSO, łączenia kont oraz zmian dostępu przy otwartym formularzu administracyjnym.
- Po `EncryptionAccountChanged` klient porównuje tożsamość, urządzenie i kopię odzyskiwania. Błąd albo przekroczenie 500 ms od rozpoczęcia sprawdzania blokuje rozmowę. Osobne połączenie głosowe natychmiast zatrzymuje szyfrowane media. Rozłączenie usuwa z pamięci klucze rozmowy, odszyfrowane dane i prywatne szkice. Po powrocie trzeba ponownie odblokować rozmowę i świadomie wznowić połączenie.
- DM obsługuje do dziesięciu plików. Podgląd zaszyfrowanego obrazu działa w pamięci, poza wspólną pamięcią podręczną. Po utracie potwierdzenia ostatniej wysyłki ręczne ponowienie sprawdza stan ochrony i wykorzystuje te same przesłane pliki oraz zaszyfrowaną kopertę. Zmiana pliku na dysku wymaga ponownego wyboru. Najpierw sprawdzić, czy wiadomość dotarła. [Zasady ochrony DM i testy](docs/direct-security.md) opisują też zachowanie po zmianie urządzenia.
- Pobrane pliki pozostają po wylogowaniu. Ustawienie `STELLARR_CACHE_DIR` włącza zapis jawnej historii kanałów na dysku. [Instrukcja klienta](README.md#history-synchronization-and-privacy) opisuje zakres zapisu.

## Powiadomienia, terminy i polecenia

Dzwonek pokazuje do 99 nieprzeczytanych wpisów. Zaproszenia są widoczne na każdym serwerze. W skrzynce wybierz **Wszystkie zaplanowane wiadomości**, aby zarządzać kolejką swojego konta ze wszystkich serwerów i rozmów. Lista kanału i zegar w DM zachowują własny zakres. Nie można planować wysyłki do szyfrowanej rozmowy.

[Obsługa zdarzeń](crates/client/src/live.rs) grupuje zmiany przez 120 ms. Odświeża licznik i otwarte widoki skrzynki, kolejek, wydarzeń i zapisów, poleceń botów, podpowiedzi oraz emoji. Po wznowieniu połączenia klient ponownie pobiera dane. Edytor i potwierdzenie pozostają otwarte. Wynik polecenia jest śledzony do zamknięcia okna. Sprawdzenie wersji przed zapisem wydarzenia lub zmianą pozycji kolejki konta nie wyklucza równoczesnej zmiany na serwerze. Zobacz [instrukcję i testy kolejki](docs/live-agenda.md).

[Powiadomienia systemowe](docs/notifications.md) obejmują wzmianki w nowych wiadomościach kanału oraz przychodzące połączenia prywatne. Windows korzysta z WinRT, Linux z usługi powiadomień sesji. Powiadomienia mają stałą treść. Otwarcie nie odbiera połączenia. Dostęp do rozmowy nadal wymaga zwykłej kontroli szyfrowania. Klient nie wybudza się po zamknięciu. Na obu systemach sprawdzić dostarczanie, dźwięk, wyciszenia i reakcję na kliknięcie po utracie dostępu do kanału.

Klient odświeża otwartą tablicę dźwięków po `SoundboardChanged` oraz informacje o aktywnościach głosowych po `VoiceActivityChanged`. Obsługa `ActivityRoomUpdate` w quizie sprawdza identyfikator aktywnej ramki. Klient obsługuje zgodne [aktywności natywne](docs/activities.md). Nie wykonuje pobranego HTML ani JavaScriptu. Sprawdzić wznowienie aktywności po rozłączeniu i cofnięcie instalacji [bota](docs/bots.md).

## Głos i obraz

Kamerę i ekran można nadawać równocześnie i zatrzymywać osobno. Widok rozmowy pokazuje do sześciu kafelków na stronie, pozwala wyróżnić osobę lub ekran i przejść na pełny ekran. Aby słuchać dźwięku udostępnianego ekranu, wyróżnij jego kafelek i włącz **Dźwięk ekranu**. Zamknięcie panelu lub wyciszenie mikrofonu nie zatrzymuje nadawania. Użyj **STOP**.

Klient preferuje UDP. Jeżeli po 350 ms od zaakceptowania odpowiedzi SFU nadal nie ma połączenia, klient może spróbować bezpośredniego ICE-TCP przez IPv4. SFU musi ogłosić ten sam adres i port dla UDP i pasywnego TCP. Mechanizm działa podczas nawiązywania połączenia. Po utracie trasy w trakcie rozmowy należy dołączyć ponownie. Klient nie obsługuje tunelu przez proxy HTTP.

[Zmiana 81ec8db1](https://github.com/Arkazzae/Stellarr/commit/81ec8db1c0ee23d0cbba6fff88112be263a32acc) dodaje [TURN](docs/media.md#instance-turn-relay). Jeśli po 1,2 s nadal nie ma połączenia, klient pobiera przez HTTPS świeże dane przekaźnika dla zalogowanego konta. Przekaźnik musi używać nazwy hosta SFU i jego uzgodnionego adresu IPv4. Klient preferuje TLS. Jeżeli instancja oferuje wyłącznie zwykły TURN, najpierw wybiera TCP. Po błędzie TLS nie przechodzi na połączenie bez TLS. Po wygaśnięciu danych dostępowych przekaźnika (zwykle po godzinie) trzeba ponownie dołączyć do rozmowy korzystającej z TURN.

W pięciu seriach lokalnych prób z zablokowanymi trasami bezpośrednimi obie strony odebrały szyfrowane pakiety Opus po 1,36–1,42 s przez TURN z UDP, TCP i TLS. Sprawdzono zamykanie połączeń, odrzucanie niezaufanych certyfikatów i błędnej nazwy hosta oraz transmisję syntetycznego obrazu z SFrame przez TURN z TCP. Testy korzystały z lokalnego SFU i tymczasowych przekaźników. Nie obejmowały publicznych sieci ani urządzeń przechwytywania.

Wideo wymaga odpowiedniej kompilacji FFmpeg. Według [instrukcji multimediów](docs/media.md) sprawdzić na sprzęcie Windows i Linuksa jednoczesne przechwytywanie, zmianę urządzeń, echo, WASAPI, portal Wayland i PipeWire. Porównać rozmowę z WWW, zatrzymanie po utracie klucza oraz przejścia między stronami przy kilku nadawcach. Dźwięk systemowy może ujawnić głosy rozmówców i powiadomienia innych aplikacji.

## Wyniki i dalsze sprawdzanie

- Dla [d55b8c620](https://github.com/Arkazzae/Stellarr/actions/runs/50640082386) i [8681ca61d](https://github.com/Arkazzae/Stellarr/actions/runs/50641608968) przeszły zadania desktop na Windows i Ubuntu 22.04 oraz chat-api. W chwili sprawdzenia [CI dla 420703382](https://github.com/Arkazzae/Stellarr/actions/runs/50642459416) nadal trwało. Ten przebieg nie obejmuje późniejszych zmian wydajności.
- Siedem lokalnych prób importu objęło m.in. trasy HTTP na 127.0.0.1, odrzucenie przekierowania, ukrywanie tokenu, zmianę uprawnień, spóźnioną odpowiedź, potwierdzenia i przewijanie. Testy klikania działały w trzech językach przy szerokościach 320, 680 i 1280 px. Porównano natywne widoki z WWW przy 320 × 700 i 1280 × 800 na danych przykładowych. Klient używa listy serwerów i osobnego kroku wznowienia. Próby nie korzystały z prawdziwego tokenu ani z Discorda. W kompilacji debug po 10 rozgrzewkach w 100 próbach zaznaczenia lub odznaczenia 500 kanałów wraz z przebudową listy uzyskano p50 628 µs, p95 1276 µs i maksimum 3955 µs. Pomiar pomija sieć i rysowanie.
- [Testy multimediów](docs/media.md) obejmują lokalny SFU, syntetyczne ścieżki, preferencję UDP i połączenie przy zablokowanym UDP z szyfrowaniem SFrame. Osobna próba z Chromium sprawdza wymianę obrazu z klientem Rust, zmianę subskrypcji i zatrzymanie ekranu przy działającej kamerze. Pozostają próby na urządzeniach i w sieciach z rzeczywistymi ograniczeniami.

## Wydajność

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
