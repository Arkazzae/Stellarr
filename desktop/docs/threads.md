# Wątki w kliencie natywnym

W menu wiadomości wybierz **Otwórz wątek**. Przy szerokości od 1280 px wątek zajmie 480 px obok rozmowy. Przycisk rozwinięcia przełącza między widokami. Tab i Shift+Tab przechodzą po przyciskach nagłówka, plusie, polu, przyciskach pola i wysyłaniu, jak w WWW, a Enter lub spacja naciska przycisk z obwódką. W węższym oknie czytnik wysuwa się nad rozmową na szerokość do 480 px, a rozwinięty zajmuje ją całą. Wątek otwarty z wiadomości od razu pokazuje to, co rozmowa ma już wczytane, i pobiera resztę. Zamknij go przyciskiem × lub Escape. Page Up i Page Down przewijają wątek. Kliknięcie tekstu początku wątku pokazuje go w kanale i na chwilę podświetla. Czytnik o szerokości 480 px zostaje otwarty, czytnik na całą szerokość się zamyka.

Strzałka przy nazwie kanału rozwija listę wszystkich jego wątków, także dla nieaktywnego kanału. Rozwiniętych może być kilka list naraz. Samo rozwinięcie nie przełącza kanału. Wybór pozycji zmienia kanał i otwiera wątek na szerokość rozmowy, gdy tylko się wczyta. Do tego czasu rozmowa zostaje na ekranie, a wiersz wątku jest przygaszony. Kolejność zależy od czasu ostatniej odpowiedzi, a przy remisie od rosnącego identyfikatora początku wątku.

## Czytanie i akcje

Kliknij awatar lub nazwę osoby z listy członków, aby otworzyć jej profil. Kliknięcie ukrytego tekstu odsłania spoiler. Otwarcie linku nadal wymaga potwierdzenia. Po odświeżeniu czytnik zachowuje stan odsłonięcia, jeśli identyfikator i tekst wiadomości się nie zmieniły. Karty GIF korzystają z ustawień dostawcy i prywatności kanału.

Wpisy w wątku mają te same akcje co w kanale. Po wskazaniu wpisu nad jego prawym górnym rogiem pojawia się pasek: trzy szybkie reakcje, wybór emoji i odpowiedź, a zależnie od autora i uprawnień także edycja, przypięcie i usunięcie. Prawy przycisk myszy na wpisie otwiera menu wiadomości z kanału. Reakcje stoją pod wpisem, a kliknięcie dodaje lub usuwa Twoją. Edycja zamienia tekst wpisu w pole w tym samym miejscu: Enter zapisuje, Escape rezygnuje, a po odmowie serwera tekst zostaje w polu. Usunięcie zadaje to samo pytanie co w kanale. W oknie węższym niż 768 px zamiast paska przy wpisie jest wielokropek, który otwiera arkusz akcji.

W pustym edytorze naciśnij ↑, aby zaznaczyć ostatni widoczny wpis. Strzałki ↑ i ↓ zmieniają zaznaczenie, Enter otwiera menu wielokropka, klawisz menu otwiera menu wiadomości, a Escape zamyka menu. Kolejne Escape usuwa zaznaczenie. Menu pozwala m.in. skopiować tekst, wybrać reakcję lub przypiąć wiadomość przy odpowiednich uprawnieniach. Zmiana wpisu podczas wyboru może wymagać ponownego otwarcia menu.

- Kliknięcie odpowiedzi oddaje lub cofa głos. Przy pojedynczym wyborze nowy głos zastępuje poprzedni. W ankiecie wielokrotnej pozostałe zaznaczenia pozostają bez zmian. Autor może wybrać **Zakończ** i potwierdzić decyzję. Termin pokazujemy w lokalnej strefie czasowej.
- Kliknięcie reakcji dodaje ją lub usuwa. Obraz otwiera galerię, nagranie można odtworzyć poza rozmową głosową, a strzałka na karcie pliku pobiera załącznik.
- Klient pobiera miniatury z serwera Stellarr. Zdarzenia reakcji, ankiet i podglądów nie wymuszają odświeżania katalogu wątków. Podczas pobierania wątku wiele zmian powoduje najwyżej jedno dodatkowe odświeżenie po otrzymaniu wyniku.

## Wysyłka i prywatność

- Enter wysyła odpowiedź. Po potwierdzeniu następna odpowiedź nadal wskazuje tę samą wiadomość początkową. Formatowanie, emoji, schowek i IME korzystają z osobnego szkicu. Szkic kanałowy pozostaje poza czytnikiem.
- Klient pobiera cały wątek osobno, również poza oknem historii. Czytnik nie wpływa na odczyt kanału, który zostaje oznaczony jako przeczytany dopiero po jego opuszczeniu. Odpowiedzi HTTP są przypisane do kanału i konkretnego otwarcia. Zdarzenie usunięcia zamyka wątek, jeśli zniknął jego początek. Po powrocie połączenia klient odświeża otwarte widoki.
- Każdy kanał i początek wątku ma osobny szkic. Tekst z wybranym terminem i dołączone pliki zostają po zmianie serwera i ponownym uruchomieniu aplikacji, [zaszyfrowane na tym urządzeniu](direct-security.md#drafts-kept-on-this-device). Plik, który wrócił, wysyła się na serwer po wybraniu **Przygotuj plik**. Gdy wątek nie ma jeszcze odpowiedzi albo zniknął, jego szkic ma własny wiersz pod kanałem, na końcu listy wątków. W razie błędu pobierania można skopiować tekst albo dwukrotnie potwierdzić usunięcie szkicu. Szkice kanału, do którego dostęp zniknął, czekają na jego powrót. Utrata dostępu do serwera je usuwa.

## Pliki i pozostałe narzędzia

Edytor wątku ma te same przyciski co edytor kanału: formatowanie, kod, GIF (gdy dostawca jest włączony), emoji i mikrofon. Przycisk wysyłania pojawia się, gdy jest co wysłać, a pole rośnie do ośmiu wierszy. W oknie węższym niż 768 px i przy dotyku zostają emoji i mikrofon, a formatowanie otwiera pierwsza pozycja menu **+**. Przycisk kodu pyta o język i zamienia szkic albo zaznaczenie w blok kodu.

Wybierz **+** w edytorze wątku. Możesz dołączyć do dziesięciu plików, utworzyć ankietę, zaplanować wiadomość lub wstawić blok kodu. GIF wymaga włączonego dostawcy. Nagranie głosowe jest dostępne poza rozmową głosową. Kod ma postać zwykłego bloku Markdown. Shift+Enter wstawia nową linię. Pliki wybrane, upuszczone lub wklejone przy otwartym wątku czekają jako karty nad paskiem zaplanowanych odpowiedzi, z postępem przesyłania: × usuwa plik, **Ponów** przesyła go ponownie, a przeciągnięcie zmienia kolejność. Wysyłanie czeka, aż wszystkie pliki będą na serwerze, i wysyła je z tekstem jako odpowiedź w wątku. **Zaplanuj wiadomość** z menu wątku albo prawy klik na przycisku wysyłania otwiera nad polem ten sam wybór terminu co na kanale; wysłanie planuje tekst i pliki jako odpowiedź na pierwszą wiadomość wątku, a pole oddaje je dopiero, gdy serwer zapisze wiadomość. Odrzucenie szkicu usuwa też jego pliki.

Nad polem wątku pasek pokazuje, ile Twoich odpowiedzi czeka na wysłanie w tym wątku i kiedy wyjdzie najbliższa. **Pokaż** otwiera ich listę zawężoną do wątku, razem z tymi, których nie udało się wysłać. Tab zatrzymuje się na **Pokaż** między przyciskami nagłówka a plusem, Enter lub spacja otwiera listę, a czytnik ekranu odczytuje przycisk razem z treścią paska. Escape zamyka listę, a wątek zostaje otwarty. Pasek korzysta z tej samej listy co kanał, więc zmiany z innych okien widać bez ponownego pobierania.

Wybór GIF-a, nagrania lub ankiety zachowuje szkic. Wysyłka, zaplanowanie i ponowienie zapamiętują identyfikator początku wątku. Usunięcie go nie powinno spowodować wysłania odpowiedzi jako niezależnej wiadomości. W razie braku potwierdzenia najpierw sprawdź, czy wpis pojawił się w rozmowie.

## Próby lokalne

Uruchom z katalogu desktop na jednorazowych danych. Test z lokalnym serwerem wymaga zbudowania stellarr-api. Test podglądu zapisuje obrazy PPM we wskazanym katalogu. Zestaw fixtures używa syntetycznego nagrania.

```sh
cargo test --locked -p stellarr-client --lib thread_
cargo test --locked -p stellarr-demo --lib thread
cargo test --locked -p stellarr-client --test wire
STELLARR_API_BIN="$PWD/../api/target/debug/stellarr-api" cargo test --locked -p stellarr-client --features fixtures --test real_api -- --ignored --exact real_api
STELLARR_PREVIEW_DIR="$(mktemp -d)"
export STELLARR_PREVIEW_DIR
cargo test --locked -p stellarr-demo --lib preview_threads -- --ignored --nocapture
```

Na macOS w kompilacji debug bez symboli zmierzono przygotowanie i układ 100 wiadomości w otwartym wątku, po 5 rozgrzewkach w 50 próbach. Zestaw tekstowy ma 100 krótkich wpisów. Zestaw mieszany zawiera 34 ankiety, 33 wpisy z dokumentem PDF i dwiema reakcjami oraz 33 linki z podglądem. Pomiar obejmuje odświeżenie czytnika z d7bc0c38. Pominięto transport, budowę danych testowych i rysowanie.

| Okno i widok | Tekst p50 / p95 / maks. (µs) | Mieszane p50 / p95 / maks. (µs) |
| --- | ---: | ---: |
| 320 × 700 | 274 / 662 / 725 | 523 / 1325 / 3140 |
| 680 × 700 | 249 / 328 / 377 | 503 / 699 / 2455 |
| 1440 × 900, rozwinięty | 251 / 420 / 541 | 503 / 1036 / 1259 |
| 1440 × 900, obok rozmowy | 250 / 296 / 357 | 488 / 620 / 822 |

Porównano zrzuty na wspólnych danych z lokalnym wydaniem produkcyjnym WWW, bez prawdziwych kont. Różnice obejmują położenie przewijanej treści, zawijanie, narzędzia edytora i menu akcji. Długie etykiety mogą być ucięte. Czytnik pokazuje datę zakończenia ankiety zamiast odliczania. Pasek, reakcje i edytor wpisu nie mają jeszcze miejsca w kolejności Tab ani w drzewie dostępności, a w wątku nie ma przycisku ani pozycji **Otwórz wątek**. Na Windows i w AppImage pozostają próby klawiatury, metod wprowadzania, odtwarzania i pobierania plików, utraty dostępu podczas wysyłki i powrotu po rozłączeniu.
