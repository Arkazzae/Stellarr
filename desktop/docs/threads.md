# Wątki w kliencie natywnym

W menu wiadomości wybierz **Otwórz wątek**. Przy szerokości od 1280 px wątek zajmie 480 px obok rozmowy. Przycisk rozwinięcia przełącza między widokami. Tab i Shift+Tab przechodzą po przyciskach nagłówka, po tym, co można nacisnąć w widocznych wiadomościach (autorze, pasku przycisków, linkach, spoilerach, kodzie, kartach, odtwarzaczach, plikach, ankietach, wydarzeniach i reakcjach), po plusie, polu, przyciskach pola i wysyłaniu, a Enter lub spacja naciska przycisk z obwódką. Z wątku obok rozmowy Tab wychodzi na obu końcach. W węższym oknie czytnik wysuwa się nad rozmową na szerokość do 480 px, a rozwinięty zajmuje ją całą. Wątek otwarty z wiadomości od razu pokazuje to, co rozmowa ma już wczytane, i pobiera resztę. Otwarcie wątku nie ustawia kursora w jego polu, jak w WWW: fokus trafia na wiersz tego wątku na pasku kanałów, a gdy go tam nie widać, zostaje na przycisku, który wątek otworzył. Aby pisać, kliknij pole albo dojdź do niego Tabem. Zamknij go przyciskiem × lub Escape. Page Up i Page Down przewijają wątek. Gdy nie widać najnowszej odpowiedzi, okrągła strzałka na dole wątku do niej wraca, a przy nieprzeczytanych ma napis.

Strzałka przy nazwie kanału rozwija listę wszystkich jego wątków, także dla nieaktywnego kanału. Rozwiniętych może być kilka list naraz. Samo rozwinięcie nie przełącza kanału. Wybór pozycji zmienia kanał i otwiera wątek na szerokość rozmowy, gdy tylko się wczyta. Do tego czasu rozmowa zostaje na ekranie, a wiersz wątku jest przygaszony. Kolejność zależy od czasu ostatniej odpowiedzi, a przy remisie od rosnącego identyfikatora początku wątku.

## Czytanie i akcje

Wiadomości wyglądają tak jak na kanale: kolejne wpisy jednej osoby stoją razem, a układ zależy od wybranej gęstości. Kliknij awatar lub nazwę osoby, aby otworzyć jej kartę. Kliknięcie ukrytego tekstu odsłania spoiler. Link otwiera się od razu w przeglądarce; aplikacja pyta tylko wtedy, gdy jego treść wygląda na inny adres. Po odświeżeniu czytnik zachowuje stan odsłonięcia, jeśli identyfikator i tekst wiadomości się nie zmieniły. GIF-y korzystają z tych samych ustawień dostawcy i prywatności co na kanale.

Wpisy w wątku mają te same akcje co w kanale. Po wskazaniu wpisu przy jego prawym górnym rogu pojawia się pasek: trzy szybkie reakcje, wybór emoji i odpowiedź, a zależnie od autora i uprawnień także edycja, przypięcie i usunięcie. Prawy przycisk myszy na wpisie otwiera menu wiadomości z kanału. Reakcje stoją pod wpisem, a kliknięcie dodaje lub usuwa Twoją. Edycja zamienia tekst wpisu w pole w tym samym miejscu: Enter zapisuje, Escape rezygnuje, a po odmowie serwera tekst zostaje w polu. Usunięcie zadaje to samo pytanie co w kanale. W oknie węższym niż 768 px zamiast paska przy wpisie jest wielokropek, który otwiera arkusz akcji.

W pustym edytorze naciśnij ↑, aby zaznaczyć ostatni widoczny wpis. Strzałki ↑ i ↓ zmieniają zaznaczenie, Enter otwiera menu wielokropka, klawisz menu otwiera menu wiadomości, a Escape zamyka menu. Kolejne Escape usuwa zaznaczenie. Menu pozwala m.in. skopiować tekst, wybrać reakcję lub przypiąć wiadomość przy odpowiednich uprawnieniach. Zmiana wpisu podczas wyboru może wymagać ponownego otwarcia menu.

- W ankiecie zaznacz odpowiedź, a w ankiecie wielokrotnej kilka, i wybierz **Zagłosuj**. **Zmień głos** pozwala wybrać jeszcze raz. Autor może wybrać **Zakończ** i potwierdzić decyzję.
- Kliknięcie reakcji dodaje ją lub usuwa. Obraz otwiera przeglądarkę obrazów, dźwięk i film grają na swojej karcie, a strzałka na karcie pliku pobiera załącznik.
- Klient pobiera miniatury z serwera Stellarr. Zdarzenia reakcji, ankiet i podglądów nie wymuszają odświeżania katalogu wątków. Podczas pobierania wątku wiele zmian powoduje najwyżej jedno dodatkowe odświeżenie po otrzymaniu wyniku.

## Wysyłka i prywatność

- Enter wysyła odpowiedź. Po potwierdzeniu następna odpowiedź nadal wskazuje tę samą wiadomość początkową. Wątek ma własny szkic, niezależny od szkicu kanału.
- Klient pobiera cały wątek osobno, również poza oknem historii. Usunięcie zamyka wątek, jeśli zniknął jego początek. Po powrocie połączenia klient odświeża otwarte widoki.
- Każdy kanał i początek wątku ma osobny szkic. Tekst z wybranym terminem i dołączone pliki zostają po zmianie serwera i ponownym uruchomieniu aplikacji, [zaszyfrowane na tym urządzeniu](direct-security.md#drafts-kept-on-this-device). Plik, który wrócił, wysyła się na serwer po wybraniu **Przygotuj plik**. Gdy wątek nie ma jeszcze odpowiedzi albo zniknął, jego szkic ma własny wiersz pod kanałem, na końcu listy wątków. Gdy wątku nie da się pobrać, **Usuń szkic** kasuje jego szkic po drugim naciśnięciu. Szkice kanału, do którego dostęp zniknął, czekają na jego powrót. Utrata dostępu do serwera je usuwa.

## Pliki i pozostałe narzędzia

Edytor wątku ma te same przyciski co edytor kanału: formatowanie, kod, GIF (gdy dostawca jest włączony), emoji i mikrofon. Przycisk wysyłania pojawia się, gdy jest co wysłać, a pole rośnie do ośmiu wierszy. W oknie węższym niż 768 px i przy dotyku zostają emoji i mikrofon, a formatowanie jest w arkuszu pod **+**. Przycisk kodu pyta o język i zamienia szkic albo zaznaczenie w blok kodu.

Wybierz **+** albo wpisz `/` w edytorze wątku. Są tam te same komendy co na kanale: plik, ankieta, wydarzenie, GIF, głosówka, planowanie, kod i spoiler. Wiadomość może mieć do dziesięciu plików, a GIF wymaga włączonego dostawcy. Shift+Enter wstawia nową linię. Pliki wybrane, upuszczone lub wklejone przy otwartym wątku czekają jako karty nad paskiem zaplanowanych odpowiedzi, z postępem przesyłania: × usuwa plik, **Ponów** przesyła go ponownie, a przeciągnięcie zmienia kolejność. Wysyłanie czeka, aż wszystkie pliki będą na serwerze, i wysyła je z tekstem jako odpowiedź w wątku. `/zaplanuj`, **+ → Zaplanuj** albo prawy klik na przycisku wysyłania otwiera nad polem ten sam wybór terminu co na kanale; wysłanie planuje tekst i pliki jako odpowiedź na pierwszą wiadomość wątku, a pole oddaje je dopiero, gdy serwer zapisze wiadomość. Odrzucenie szkicu usuwa też jego pliki.

Nad polem wątku pasek pokazuje, ile Twoich odpowiedzi czeka na wysłanie w tym wątku i kiedy wyjdzie najbliższa. **Pokaż** otwiera ich listę zawężoną do wątku, razem z tymi, których nie udało się wysłać. Tab zatrzymuje się na **Pokaż** między przyciskami nagłówka a plusem, Enter lub spacja otwiera listę, a czytnik ekranu odczytuje przycisk razem z treścią paska. Escape zamyka listę, a wątek zostaje otwarty. Pasek korzysta z tej samej listy co kanał, więc zmiany z innych okien widać bez ponownego pobierania.

Wybór GIF-a, nagrania lub ankiety zachowuje szkic. Wysyłka, zaplanowanie i ponowienie zapamiętują identyfikator początku wątku. Usunięcie go nie powinno spowodować wysłania odpowiedzi jako niezależnej wiadomości. W razie braku potwierdzenia najpierw sprawdź, czy wpis pojawił się w rozmowie.

## Próby lokalne

Uruchom z katalogu desktop na jednorazowych danych. Test z lokalnym serwerem wymaga zbudowania stellarr-api. Test podglądu zapisuje obrazy PPM we wskazanym katalogu. Z funkcją `fixtures` rozmowy testowe grają syntetyczny dźwięk.

```sh
cargo test --locked -p stellarr-client --lib thread_
cargo test --locked -p stellarr-demo --lib thread
cargo test --locked -p stellarr-client --test wire
STELLARR_API_BIN="$PWD/../api/target/debug/stellarr-api" cargo test --locked -p stellarr-client --features fixtures --test real_api -- --ignored --exact real_api
STELLARR_PREVIEW_DIR="$(mktemp -d)"
export STELLARR_PREVIEW_DIR
cargo test --locked -p stellarr-demo --lib preview_threads -- --ignored --nocapture
```
