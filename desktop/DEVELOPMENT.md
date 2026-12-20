# Stellarr Desktop przed przerwą w pracach

**Stan na 20 grudnia 2026 r.** Gałąź `dev`, kod do [99c3d028f](https://github.com/Arkazzae/Stellarr/commit/99c3d028f0ac501f602f4a74ecae19644399cd09) włącznie. Od 0.3.0 do tego punktu zapisano 124 commity, przed dodaniem niniejszej dokumentacji. Punktem odniesienia jest [wydanie desktop-v0.3.0](https://github.com/Arkazzae/Stellarr/tree/desktop-v0.3.0/desktop) z [opisem funkcji i ograniczeń](releases/0.3.0.md). Poniższe zmiany dotyczą kodu rozwojowego. Klient dla Windows i Linuksa korzysta z Rust, winit i wgpu, bez WebView. Przeglądarka systemowa służy m.in. do autoryzacji SSO. Przeglądarka używana w testach porównawczych nie jest częścią interfejsu.

## Od czego zacząć po powrocie

1. Sprawdź [wynik CI dla 7959888d](https://github.com/Arkazzae/Stellarr/actions/runs/50583038445). Podczas sporządzania tej notatki zadania jeszcze trwały. Uruchom testy na aktualnym końcu `dev` na obu platformach. Nowsze zmiany dotyczą m.in. kart użytkowników, języka i sygnalizacji pisania.
2. Przejrzyj obsługę zdarzeń w [worker.rs](crates/client/src/worker.rs) i [session.rs](crates/app/src/session.rs). Porównaj ją z [adapterami WWW](../web/src/stellarr/adapters/index.ts) i [typami zdarzeń](../web/src/stellarr/lib/realtime/types.ts). Najpierw sprawdź unieważnienie kluczy i dostępu do danych.
3. Porównaj na dwóch kontach te same kanały, wiadomości i uprawnienia. Po każdej zmianie sprawdź drugi klient bez odświeżania, po ponownym połączeniu i po zmianie serwera. Osobno sprawdź trwałość szkiców oraz zmianę uprawnień podczas otwartego okna.
4. Powtórz pomiary na końcowym kodzie i testy na fizycznych urządzeniach. Zachowaj identyfikator rewizji, system, sprzęt i parametry próby przy każdym wyniku.

## Co działa i co pozostało

| Obszar | Zaimplementowano na `dev` | Następna weryfikacja lub brak |
| --- | --- | --- |
| Nawigacja i wygląd | Lista serwerów, katalog, zwijane grupy kanałów, dzwonek, lista osób, stany obecności i karty profilu z domyślnymi banerami. Działa też wejście na serwer bez dostępnego kanału tekstowego. | Dokończyć wspólny układ kanałów tekstowych i głosowych w sekcjach, przeciąganie kanałów, sekcji i uczestników. Kolejność można zmieniać w ustawieniach. WWW przełącza serwery kliknięciem. |
| Administracja serwerem | Ustawienia kanałów i sekcji, role, uprawnienia osób, dziennik audytu, usuwanie i blokowanie członków oraz przenoszenie uczestników rozmowy. | Dodać obsługę importu z Discorda i sprawdzić dostęp do każdej operacji po zmianie roli. |
| Profile i kontakty | Z karty można otworzyć rozmowę, wyświetlić opcje znajomości i zależne od uprawnień działania moderacyjne. Nazwa autora wiadomości otwiera profil lub szczegóły integracji. | WWW ma pole wiadomości w karcie. Desktop przechodzi do DM z kontrolą szyfrowania. Sprawdzić własne banery, role, daty dołączenia, menu kontekstowe oraz widok po cofnięciu uprawnień. |
| Wiadomości | Polskie znaczniki czasu lokalnego, separatory dni, formatowanie, podpowiedzi, pliki, ankiety, reakcje, galeria, animowane GIF i WebP. Panel boczny obsługuje wyszukiwanie, linki, multimedia, przypięcia i wątki. Ctrl+F przeszukuje lokalną historię. | Dodać wyszukiwarkę i wybór GIF-ów. Sprawdzić rozwijanie wątków na całą szerokość, skok do starego wyniku po zmianie historii i skróty klawiaturowe. Okno historii ma do 1000 wpisów. Liczniki mogą pomijać starsze nieprzeczytane wiadomości. Brakuje pełnego składu dwukierunkowego. |
| Język i ustawienia | `98ac11173` obejmuje logowanie i ustawienia wyglądu w PL, EN i DE. Działają wybór języka, synchronizacja preferencji konta i lokalizacja dat. Sprawdzono 13 testów tego zakresu. | Wiele ekranów i komunikatów błędów nadal jest po polsku. Zweryfikować długie etykiety, tłumaczenia czatu i własne palety. Własne definicje są zachowywane, ale wyświetla się Midnight. |
| Konto i bezpieczeństwo | Rejestracja, reset hasła, MFA, zarządzanie sesjami, awatary i [klucze dostępu](docs/passkeys.md). Windows korzysta z WebAuthn, Linux z libfido2. | Dokończyć łączenie kont z zewnętrznymi dostawcami tożsamości. Sprawdzić urządzenia FIDO2 i okna systemowe na obu platformach, dostarczanie poczty i powrót z SSO. Linux ma ograniczenia dotyczące liczby podłączonych kluczy. |
| DM i E2EE | Żądanie i akceptacja szyfrowania, odblokowanie, kod bezpieczeństwa, rotacja, historia, migracja kopii PIN, zaszyfrowane pliki oraz SFrame w rozmowach. | Weryfikacja rozmówcy trwa do końca sesji. DM przyjmuje jeden plik, zaszyfrowane załączniki nie mają podglądu w rozmowie. Przetestować zmianę tożsamości na innym urządzeniu, zatrzymanie połączenia i ponowne odblokowanie bez automatycznego przejścia na tekst jawny. |
| Głos i obraz | Wybór i testy urządzeń, lokalny podgląd, udostępnianie, dźwięk systemu, obróbka głosu, skróty i tablica dźwięków. [Instrukcja multimediów](docs/media.md) opisuje zależności i zgody. | Jednocześnie jeden lokalny i jeden zdalny obraz. Dźwięk systemowy obejmuje całe wyjście. Wideo wymaga osobnego FFmpeg. Brak pośrednika TURN i awaryjnego TCP. Sprawdzić sterowniki, portal Wayland, przechwytywanie okien, echo i rozmowy z WWW na sprzęcie. |
| Powiadomienia i terminy | Skrzynka, oznaczanie jako przeczytane, wyciszenia, planowanie wiadomości, cykle wydarzeń, zapisy i lista oczekujących. Formularze obsługują czas lokalny i strefy IANA. | Wdrożyć dostarczanie powiadomień systemowych. Sprawdzić odznaki, wyciszenia przy nieaktywnym oknie i odświeżanie kolejki na drugim urządzeniu. Zweryfikować zmianę czasu i równoczesną edycję wydarzenia. |
| Boty, webhooki i aplikacje | [Boty i webhooki](docs/bots.md) mają osobne oznaczenia i karty. Desktop obsługuje katalog, instalacje i polecenia. [Aktywności](docs/activities.md) obsługują zgodne quizy indywidualne i grupowe. | Sprawdzić wyniki poleceń, wycofane instalacje i wznowienie sesji. Import pakietu do instancji nie gwarantuje działania w kliencie. Desktop rozpoznaje profil `[native:quiz-v1]` i odczytuje dane quizu. Nie uruchamia dowolnego HTML ani JavaScriptu z pakietów WWW. |

### Aktualizacje na żywo i API

- `99c3d028f` dodaje sygnalizację pisania na aktywnym kanale tekstowym. Klient ogranicza wysyłanie do jednego zdarzenia na trzy sekundy na kanał i wygasza wskaźnik po maksymalnie sześciu sekundach. Sprawdzono scenę, proces obsługi sesji i lokalne połączenie testowe.
- Dodać bezpośrednią obsługę `EncryptionAccountChanged` i sprawdzić reakcję na zmianę klucza konta, również w czasie połączenia. Obsłużyć `MessageEmbedsUpdated` i sprawdzić aktualizację podglądu i wysokości wpisu bez przesunięcia czytanej wiadomości.
- Zaimplementować obsługę `ServerUpdated` i `SectionOrderChanged` oraz uzupełnić `ChannelLayoutChanged`. Obecna kontrola utraty widoczności nie pokrywa wszystkich zmian nazwy i kolejności. Przy zmianie układu porównywać identyfikatory serwera i kanału, odrzucać spóźnione odpowiedzi oraz usuwać niedostępną historię z pamięci podręcznej.
- W procesie obsługi sesji dodać bezpośrednie reakcje na `EmojiChanged`, `NotificationInboxChanged`, `SoundboardChanged`, `VoiceActivityChanged` i `ActivityRoomUpdate`. Moduł głosowy obsługuje już odtwarzanie przez `SoundboardPlayed` i `JoinSoundPlayed`.
- Podłączyć `ChannelCommandsChanged` i `CommandFinished` do widoku poleceń botów, `EventChanged` i `EventSignupChanged` do wydarzeń oraz `ScheduledMessageChanged` i `ScheduledMessageRemoved` do kolejki wysyłki. Udane żądanie HTTP potwierdza tylko daną operację. Osobno trzeba zweryfikować aktualizację otwartego widoku i odtworzenie stanu po rozłączeniu.

**Dane lokalne.** Ustawienie `STELLARR_CACHE_DIR` włącza zapis jawnej historii kanałów na dysku. Pobrane pliki pozostają po wylogowaniu. Preferencje urządzeń zapisane lokalnie są wspólne dla kont korzystających z tego samego profilu systemowego. Szczegóły opisuje [instrukcja klienta](README.md#history-synchronization-and-privacy).

## Porównanie z WWW

[Macierz ekranów](docs/parity.md) opisuje wcześniejszy stan i metodę porównania. Po kolejnych zmianach zestawiono produkcyjny interfejs WWW na lokalnych danych z natywną sceną Rust. Użyto tych samych nazw, identyfikatorów, trzech wpisów i sześciu osób. Rozmiary 1440 × 900, 1280 × 800, 980 × 700 i 680 × 680 obejmują pełną listę osób, kolumnę awatarów oraz wysuwane panele. Sprawdzić ponownie układ na wąskim ekranie, grubość pisma, fokus edytora, obsługę dotykową, skale DPI i dostępność z klawiatury. Zrzuty z danymi testowymi nie potwierdzają działania sieci ani dostępności systemowej.

## Wyniki i powtarzanie testów

- Lokalnie dla `99c3d028f` przeszły `cargo fmt --all --check` i `cargo clippy --workspace --all-targets --locked -- -D warnings`. W `cargo test --workspace --locked` przeszło 197 testów, 0 zakończyło się błędem, 35 pominięto. Cargo ostrzega o przyszłej niezgodności zależności `block 0.1.6` na macOS.
- [CI dla 0f430c485](https://github.com/Arkazzae/Stellarr/actions/runs/50580970580) zakończyło się powodzeniem na Windows i Linuksie. W [przebiegu dla 6d51c5ba](https://github.com/Arkazzae/Stellarr/actions/runs/50582399213) nie przeszło pięć z sześciu testów `wire`. Zestaw `real_api` przeszedł 17 z 17. Po poprawce obsługi równoległych żądań w serwerze testowym w `7959888d` lokalnie pięć kolejnych przebiegów `wire` zakończyło się wynikiem 6 z 6.
- Na `88ea17f2e` czysty eksport przeszedł sprawdzanie formatowania oraz `cargo check --locked -p stellarr-desktop`. Wcześniejszy test `1a5f96c57` porównał osiem klatek CPU z Metalem. Wszystkie były zgodne. Metal nie zastępuje testu Vulkan lub DirectX na platformach docelowych.
- Na Apple M5 w trybie release zarejestrowano po 120 klatek przewijania w 15 parach prób. Mediany czasu zapisu poleceń rysowania wyniosły 58,626 µs dla 0.3.0, 64,719 µs dla wcześniejszego `dev` i 30,901 µs po zmianie `22e234a61`. Wszystkie pary wykazały poprawę po zmianie. Pomiar obejmuje etap CPU, więc nie wyznacza liczby klatek na sekundę.
- W 31 krótkich parach dla 10 000 wiadomości w teście przygotowania historii `912fb9376` nadal potrzebował o 0,81% więcej czasu na przygotowanie i o 3,60% więcej na ponowny skład względem 0.3.0. Powtórzyć po zmianach typografii i separatorów dat.
- Na `6d51c5ba` od lokalnego POST do aktualizacji migawki po trzech próbach rozgrzewkowych i 40 pomiarach uzyskano p50 2,292 ms, p95 3,322 ms i maksimum 3,727 ms. Wynik dotyczy połączenia lokalnego.

Z katalogu `desktop/` uruchomić najpierw poniższe polecenia.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test --locked -p stellarr-client --test wire
```

Następnie wykonać [testy z lokalnym serwerem i test okna](README.md#checks-and-snapshots) oraz [pomiary CPU, pamięci podręcznej i GPU](README.md#measuring-performance). Zestawy oznaczone `--ignored` wymagają osobnego uruchomienia. Testy API korzystają z jednorazowych danych. Nie używać do nich kont produkcyjnych.
