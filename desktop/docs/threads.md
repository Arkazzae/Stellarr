# Wątki w kliencie natywnym

W menu wiadomości wybierz **Otwórz wątek**. Przy szerokości od 1280 px wątek zajmie 480 px obok rozmowy. Przycisk rozwinięcia lub Tab w aktywnym wątku przełącza między widokami. W węższym oknie czytnik zajmuje całą kolumnę rozmowy. Zamknij go przyciskiem × lub Escape. Page Up i Page Down przewijają wątek.

Ikona wątku przy nazwie kanału pobiera listę także dla nieaktywnego kanału. Klient utrzymuje jedną rozwiniętą listę. Samo rozwinięcie nie przełącza kanału. Wybór pozycji zmienia kanał i otwiera wątek na szerokość rozmowy. Kolejność zależy od czasu ostatniej odpowiedzi, a przy remisie od rosnącego identyfikatora początku wątku. Wątki pozostają też dostępne w panelu historii kanału.

## Wysyłka i prywatność

- Enter wysyła odpowiedź. Po potwierdzeniu następna odpowiedź nadal wskazuje tę samą wiadomość początkową. Formatowanie, emoji, schowek i IME korzystają z osobnego szkicu. Szkic kanałowy pozostaje poza czytnikiem.
- Klient pobiera cały wątek osobno, również poza oknem historii. Otwarcie czytnika wstrzymuje automatyczne potwierdzanie odczytu kanału. Odpowiedzi HTTP są przypisane do kanału i konkretnego otwarcia. Zdarzenie usunięcia zamyka wątek, jeśli zniknął jego początek. Po powrocie połączenia klient odświeża otwarte widoki.
- Szkice są przechowywane w pamięci, oddzielnie dla kanału i początku wątku. Gdy wątek nie ma jeszcze odpowiedzi albo zniknął, lista pozwala wrócić do **Niewysłanej odpowiedzi**. W razie błędu pobierania można skopiować tekst albo dwukrotnie potwierdzić usunięcie szkicu. Po utracie dostępu do kanału jego szkice są usuwane.

## Pliki i pozostałe narzędzia

Wybierz **+** w edytorze wątku. Możesz dołączyć do dziesięciu plików, utworzyć ankietę, zaplanować wiadomość lub wstawić blok kodu. GIF wymaga włączonego dostawcy. Nagranie głosowe jest dostępne poza rozmową głosową. Kod ma postać zwykłego bloku Markdown. Shift+Enter wstawia nową linię. Menu plików pozwala zaplanować wysyłkę wraz z załącznikami.

Potwierdzenie plików i formularz terminu pobierają kopię szkicu. Jeśli treść zmienisz tylko w formularzu, oryginał pozostanie w edytorze. Wybór GIF-a, nagrania lub ankiety zachowuje szkic. Wysyłka i ręczne ponowienie zapamiętują identyfikator początku wątku. Usunięcie go nie powinno spowodować wysłania odpowiedzi jako niezależnej wiadomości. W razie braku potwierdzenia najpierw sprawdź, czy wpis pojawił się w rozmowie.

## Próby lokalne

Uruchom z katalogu desktop na jednorazowych danych. Test z lokalnym serwerem wymaga zbudowania stellarr-api. Test podglądu zapisuje obrazy PPM we wskazanym katalogu. Zestaw fixtures używa syntetycznego nagrania.

```sh
cargo test --locked -p stellarr-client --lib thread_
cargo test --locked -p stellarr-demo --lib thread
cargo test --locked -p stellarr-client --test wire
STELLARR_API_BIN="$PWD/../api/target/debug/stellarr-api" cargo test --locked -p stellarr-client --features fixtures --test real_api -- --ignored --exact real_api
THREAD_OUT="$(mktemp -d)"
export THREAD_OUT
cargo test --locked -p stellarr-demo --lib preview_threads -- --ignored --nocapture
```

Na macOS w kompilacji debug bez symboli pomiar z cf1f8a1a objął przygotowanie i układ 100 krótkich wiadomości w otwartym wątku, po 5 rozgrzewkach w 50 próbach. Pominięto transport, budowę danych testowych i rysowanie.

| Okno i widok | p50 µs | p95 µs | maks. µs |
| --- | ---: | ---: | ---: |
| 320 × 700 | 274 | 342 | 365 |
| 680 × 700 | 275 | 325 | 335 |
| 1440 × 900, rozwinięty | 260 | 300 | 362 |
| 1440 × 900, obok rozmowy | 268 | 380 | 598 |

Porównano także zrzuty na wspólnych danych z lokalnym wydaniem produkcyjnym WWW, bez prawdziwych kont. Różnice obejmują układ narzędzi edytora, zawijanie, wygląd zaznaczenia i akcje wierszy. Czytnik wyświetla tekst, a w przypadku wpisu bez tekstu pytanie ankiety lub nazwę pierwszego pliku. Pełne karty plików, interaktywne ankiety, reakcje i podglądy pozostają w rozmowie kanałowej. Na Windows i w AppImage sprawdzić klawiaturę, metody wprowadzania, utratę dostępu podczas wysyłki i powrót po rozłączeniu.
