# Czytniki ekranu w kliencie natywnym

[Adapter okna](../crates/app/src/main.rs) powstaje przed pierwszym pokazaniem okna. AccessKit 0.25.2 i accesskit_winit 0.34.3 korzystają z UI Automation w Windows (accesskit_windows 0.35.3) oraz z AT-SPI w Linuksie (accesskit_unix 0.24.2, atspi 0.29.0, async-io). [Licencje](../packaging/ACCESSKIT.txt) trafiają do AppImage, instalatora Windows i ZIP.

[Most](../crates/app/src/accessibility.rs) czeka na żądanie początkowego drzewa. Przy prezentacji klatki porównuje widoczny stan z ostatnią migawką. Przekazuje zmienione węzły i fokus, pomija identyczne klatki, po dezaktywacji zwalnia migawkę. Współrzędne uwzględniają skalę okna. Osobne zdarzenia winit obsługują czytnik i pracę klienta w tle. Akcje wymagają aktywnego okna, zgodnego bieżącego widoku i obsługi danej akcji przez wskazany element. Zmiana formularza, listy serwerów lub układu nawigacji unieważnia stare identyfikatory.

## Co sprawdzić

Na maszynie testowej z NVDA w Windows x64 i osobno z Orcą w sesji Linuksa z AT-SPI uruchomić odpowiednią paczkę. Do prób używać danych syntetycznych. Sprawdzić również uruchomienie czytnika po otwarciu okna.

1. Na ekranie logowania przejść po polach klawiszem Tab. Sprawdzić etykiety, rolę hasła, zmianę języka i aktywację Demo. Wartości pól, w tym adres instancji, mają pozostać puste w drzewie.
2. Przejść między kanałami, przewinąć historię i zmienić skalę. Porównać fokus i położenie z oknem. W wąskim oknie otworzyć nawigację, następnie listę osób. Zasłonięte wiadomości i edytor mają zniknąć z drzewa.
3. Na testowym serwerze z uprawnieniami do zmiany kolejności ustawić fokus na kanale. Spacja podnosi element, strzałki góra i dół zmieniają cel. Escape anuluje. Powtórzyć i potwierdzić Enterem. Region statusu powinien ogłosić kolejne położenia oraz anulowanie lub zlecenie przeniesienia. Dopiero odpowiedź serwera rozstrzyga wynik. Sprawdzić też sekcje i uczestników rozmowy głosowej.
4. Przejść do prywatnej rozmowy, zamknąć okno dialogowe i wrócić. Sprawdzić brak prywatnej treści i możliwość ponownego odczytu kanału. Zweryfikować odrzucenie akcji dla nieaktualnego celu po wymianie listy serwerów.
5. Otworzyć panel kanału w oknie szerokim na 1280 px i w węższym. Przejść Tabem przez karty, pole wyszukiwania i wyniki, zmienić kartę strzałkami i otworzyć wynik. Sprawdzić odczyt pustej listy i błędu oraz powrót fokusu do przycisku panelu po Escape.
6. Dołączyć do kanału głosowego z kilkoma osobami i udostępnionym ekranem, otworzyć **A/V**. Przejść po kafelkach klawiszem Tab i sprawdzić etykiety „Pokaż na scenie: …” i „Oglądaj: … (ekran)”. Aktywować kafelek z czytnika i sprawdzić, że fokus trafia na **Siatka**. W wąskim oknie przejść do ostatniego kafelka i sprawdzić przewinięcie. W rozmowie prywatnej sprawdzić odczyt nazwy rozmówcy i stanu „Dzwonię…”. Zamknąć panel i sprawdzić powrót drzewa kanału.
7. Otworzyć ustawienia użytkownika. Przejść Tabem po kartach, przełącznikach i tabeli powiadomień. Przełączyć przełącznik Enterem i sprawdzić odczyt nowego stanu. Zmienić nazwę wyświetlaną i sprawdzić ogłoszenie paska zapisu bez wpisanej wartości. W trakcie rozmowy otworzyć scenę skrótem głosowym przy otwartych ustawieniach i sprawdzić, że czytnik widzi scenę, a po Escape znowu ustawienia.

## Zakres i ograniczenia

[Drzewo](../crates/demo/src/accessibility.rs) obejmuje podstawowe formularze, przyciski nawigacji, osoby, tekst widocznych wierszy kanału i edytor bez wartości. Zawartość szkicu, zaznaczenie i położenie kursora tekstowego pozostają poza drzewem. Przyciski edytora kanału, w tym pasek formatowania, mają nazwy z klienta WWW. Panel kanału ma pięć kart z oznaczeniem wybranej, przycisk zamknięcia, pole wyszukiwania bez wartości, przycisk dla każdego wyniku, przypięcia, pliku i linku oraz region statusu z komunikatem listy. Błąd listy ma wysoki priorytet. Przycisk panelu podaje stan włączenia, a dzwonek liczbę nieprzeczytanych powiadomień. Zadokowany panel pozostawia rozmowę w drzewie, a szuflada w węższym oknie ją zasłania. Tab za ostatnią kontrolką rozmowy przechodzi do zadokowanego panelu. Wysyłanie, nagrywanie, wejście do rozmowy głosowej oraz w widoku rozmowy włączenie mikrofonu, kamery i udostępnianie ekranu wymagają zwykłej obsługi klawiaturą lub wskaźnikiem. Otwarte menu osoby zastępuje drzewo węzłem menu z nazwą osoby, suwakiem głośności od 0 do 200 z krokiem 5 i pozycjami menu. Fokus wskazuje bieżącą pozycję. Po zamknięciu wraca do wiersza, z którego otwarto menu. Przycisk z kropkami w wierszu listy osób ma etykietę „Więcej działań: imię”. Komunikaty przeciągania korzystają z aktywnego regionu o wysokim priorytecie. Dokładne położenie docelowe podaje tryb klawiaturowy.

Wiadomości z formatowaniem, spoilerami, adresami i podejrzanymi ciągami są zastępowane etykietą ukrytej treści. Filtr może ukryć zwykłą wypowiedź i nie rozpozna dowolnego sekretu wpisanego jako zwykły tekst. Zwykła treść widocznego kanału jest udostępniana lokalnej technologii wspomagającej. Nie ma automatycznego odczytu kolejnych wiadomości jako powiadomień. Otwarte ustawienia użytkownika zastępują drzewo oknem dialogowym z opisem bieżącej strony. Scena rozmowy i panel głosowy otwarte nad nimi mają pierwszeństwo, a po ich zamknięciu drzewo wraca do ustawień. Strony są kartami z zaznaczeniem bieżącej. Przełączniki, w tym komórki tabeli powiadomień, podają stan. Komórki, których nie da się zmienić, są etykietami z powodem w opisie. Pola mają role pól tekstowych bez wartości. Region statusu odczytuje błąd zapisu i stan paska zapisu. Fokus czytnika i klawiatury wskazuje ten sam element. Panele DM, wątki, karty osób, galeria, wybór emoji, okna narzędzi, dodatkowe etapy uwierzytelniania i część kontrolek nie mają jeszcze własnych opisów. Okna zasłaniające rozmowę wyłączają odczyt tła.

Otwarty widok rozmowy zastępuje drzewo kanału. Zawiera przyciski kafelków z etykietami jak w WWW, przyciski nad obrazem i paska, nazwy kafelków bez akcji oraz w rozmowie prywatnej nazwę rozmówcy ze stanem połączenia i szyfrowania. Nazwy osób przechodzą przez ten sam filtr co wiadomości. Czas rozmowy, mówienie i wyciszenie nie trafiają do drzewa. Przychodzące połączenie nad widokiem rozmowy wyłącza jego odczyt.

## Kontrole lokalne

Z katalogu desktop uruchomić następujące polecenia.

```sh
cargo test --locked -p stellarr-desktop -p stellarr-demo accessibility
cargo test --locked -p stellarr-demo --lib shell::media::access
cargo test --locked -p stellarr-desktop accessibility_cost -- --ignored --nocapture
cargo run --locked -p stellarr-desktop -- --smoke-test
```

Dla implementacji z 4b4da54a, na Apple M5, macOS 27 arm64, w profilu testowym bez optymalizacji, po 10 seriach rozgrzewki wykonano 100 serii na widoku 1280 × 800 z 1000 wpisów na kanał. W każdej serii mierzono średni czas pojedynczego sprawdzenia. Przy wyłączonym moście (1000 sprawdzeń) p50 i p95 wyniosły 8 ns. Przy aktywnym moście i niezmienionym widoku (10 sprawdzeń) p50 wyniosło 116,75 µs, p95 216,28 µs, maksimum 472,63 µs. Pomiar pomija systemowy adapter, odczyt mowy, rysowanie i sieć. Test okna na Metal dał osiem zgodnych klatek. Testy syntetyczne zdarzeń i klatek nie potwierdzają działania NVDA ani Orki na sprzęcie docelowym.
