# Aktywności w Stellarr Desktop

Na kanale tekstowym otwórz menu **+** obok pola wiadomości i wybierz **Aktywności · dla mnie**. Po połączeniu z kanałem głosowym w tym samym menu pojawia się też **Aktywności** z nazwą kanału. W panelu **A/V** otwiera go przycisk **Aktywności**. Katalog pobiera z serwera zainstalowane pakiety, ich kategorie, autora, liczbę miejsc i dostępność na komputerze.

Wybierz quiz i rozpocznij rundę lub dołącz do trwającej gry. Ponowne otwarcie tej samej sesji przejmuje Twoje miejsce z innego urządzenia. Drużyna odpowiada wspólnie. Serwer przyjmuje pierwszą odpowiedź na aktualne pytanie. Po zakończeniu rundy klient próbuje zapisać najlepszy wynik na Twoim koncie. Wynik należy do aktywności i jest wspólny dla obu trybów.

**Opuść aktywność** wyświetla wynik żądania wyjścia. Esc zamyka okno i zleca wyjście w tle. Prowadzący może też wybrać **Zakończ dla wszystkich** i potwierdzić decyzję. Klient odświeża pokój po zdarzeniu `ActivityRoomUpdate` z bieżącej sesji i co dwie sekundy bez zmian, dopóki okno jest otwarte. Zdarzenie `VoiceActivityChanged` aktualizuje oznaczenia uczestników i otwarty katalog bez automatycznego dołączania do gry. Po nagłym zamknięciu procesu lub awarii sieci miejsce może pozostać zajęte do wygaśnięcia sesji na serwerze.

## Jak przygotować quiz

[Orbita](../examples/activities/orbita/) zawiera pięć pytań, ikonę i osobny interfejs dla klienta WWW. Pakiet wymaga instalacji przez właściciela instancji, tak jak inne aktywności SDK. Polecenia z katalogu głównego repozytorium sprawdzają pakiet i tworzą lokalne wydanie.

```sh
node sdk/cli.js validate --dir desktop/examples/activities/orbita
node sdk/cli.js pack --dir desktop/examples/activities/orbita --out /tmp/stellarr-orbita
```

W pliku `stellarr.json` ustaw protokół 1, kategorię `quiz`, tryb współdzielony `shared` i opis zaczynający się od `[native:quiz-v1] ` ze spacją. Pomiń uprawnienia i zewnętrzne połączenia. Wybierz tryby uruchomienia `voice` lub `personal`, ewentualnie oba. Dla nowej gry użyj własnego identyfikatora. Opis jest widoczny także na stronie WWW.

Umieść `quiz.json` w katalogu głównym pakietu. Pole `correct` wskazuje odpowiedź, licząc od zera.

```json
{"schema":1,"questions":[{"prompt":"Ile dni ma tydzień?","choices":["Pięć","Siedem"],"correct":1}]}
```

Plik może mieć do 64 KiB i od 1 do 64 pytań. Każde pytanie ma do 300 bajtów UTF-8 i od 2 do 6 różnych odpowiedzi po maksymalnie 60 bajtów. Dodatkowe pola, znaki sterujące i puste teksty powodują odrzucenie pliku. Stan pokoju ma postać `{"answers":[]}` z kolejnymi indeksami odpowiedzi. Prywatny rekord ma postać `{"quizBest":3}`. Odpowiedzi są jawne w pakiecie. Quiz służy do wspólnej zabawy.

## Granice obsługi

Interfejs desktopowy w Rust działa na serwerach HTTPS z pakietami w tej samej domenie. Wymaga zgodności identyfikatora wydania z indeksem plików. Pobiera wyłącznie `quiz.json` z ustalonej ścieżki sesji, bez ciasteczka konta i bez przekierowań. Pliki HTML i skrypty pakietu obsługuje wyłącznie klient WWW. Osobna domena aktywności, osadzone odtwarzacze, kamera, mikrofon i dowolne aplikacje JavaScript pozostają poza zakresem tej wersji.

Serwer udostępnia indeks plików dopiero po przydzieleniu miejsca. Katalog blokuje pakiety bez deklaracji obsługi. Jeśli po uruchomieniu klient wykryje błędną deklarację, niezgodne dane lub osobną domenę, od razu wysyła żądanie wyjścia.
