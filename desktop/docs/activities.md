# Aktywności w Stellarr Desktop

Na kanale tekstowym otwórz menu **+** obok pola wiadomości i wybierz **Aktywności · dla mnie**. Po połączeniu z kanałem głosowym w tym samym menu pojawia się też **Aktywności** z nazwą kanału. W widoku rozmowy ten sam wybór otwiera przycisk **Aktywności**. Gdy Twoja aktywność już trwa na tym kanale, przycisk ją pokazuje.

## Wybór aktywności

Wybór wygląda jak w kliencie WWW. Po lewej są kategorie z liczbą aktywności, a od czterech aktywności także wyszukiwarka. Po prawej są karty z nazwą, autorem, opisem, liczbą graczy i kategorią. Karta pokazuje okładkę pakietu, a bez niej jego ikonę, przyciętą do karty jak w kliencie WWW. Ikona stoi też przy nazwie na karcie, na pasku i w oknie. Obrazy przychodzą z tego samego serwera, z adresów, które podaje lista aktywności. Dopóki nie dotrą albo gdy pakiet ich nie ma, karta pokazuje inicjały na kolorze aktywności. W oknie węższym niż 768 px kategorie stoją w jednym rzędzie nad kartami, który kółko myszy przesuwa w bok, a każda karta zajmuje cały wiersz.

Kliknięcie karty od razu uruchamia aktywność. Na kanale głosowym uruchamia ją dla wszystkich na kanale, a w trybie dla mnie otwiera ją w oknie. Na kanale głosowym przycisk **Solo** na karcie otwiera aktywność tylko dla Ciebie. Gdy na kanale coś trwa, nad kartami jest wiersz **Trwa na kanale** z przyciskiem **Dołącz**. Zamiast przycisku pojawia się **Komplet**, gdy nie ma wolnych miejsc, albo powód, dla którego ta aktywność nie zadziała na komputerze. Ktoś, kto już jest w środku, nie traci miejsca przez komplet.

Kartę, której ten klient nie uruchomi, widać przygaszoną z powodem pod spodem: pakiet działa tylko w kliencie WWW, deklaruje nieznany rodzaj, ma błędną deklarację albo nie obsługuje komputerów. Kliknięcie takiej karty nic nie wysyła. Odmowę serwera, na przykład brak miejsc, karta pokazuje na czerwono, a wybór od razu pobiera listę jeszcze raz. Gdy serwer nie odpowiada, wybór podaje, za ile sekund spróbuje ponownie: po 3, 6, 12 i 24 sekundach, a potem co 30 sekund. **Spróbuj teraz** ponawia od razu. Otwarty wybór na kanale głosowym odświeża się po zdarzeniu `VoiceActivityChanged`.

## Okno, pokój, scena i pełny ekran

Twoja aktywność otwiera się w oknie nad aplikacją. Okno przeciągasz za pasek tytułu albo jego róg. Po zaznaczeniu paska Tabem strzałki przesuwają okno, a ze Shiftem zmieniają jego rozmiar. Przyciski na pasku włączają pełny ekran, chowają aktywność w tło, powiększają ją na cały pokój i ją zamykają. W oknie węższym niż 768 px aktywność zawsze zajmuje pokój.

Dopóki Twoja aktywność działa, stopka paska kanałów ma jej wiersz nad dokiem rozmowy, jak w kliencie WWW. Wiersz pokazuje znak aktywności, jej nazwę i to, gdzie jest: **W oknie**, **Powiększona** albo **W tle**. Kliknięcie wiersza chowa okno, a gdy okna nie widać, pokazuje je z powrotem. Na wąskim ekranie wiersz zamyka szufladę i pokazuje aktywność w pokoju. Krzyżyk obok wiersza zamyka aktywność. Widać go po najechaniu na wiersz albo po zaznaczeniu go klawiaturą, a na ekranie dotykowym zawsze. Aktywność na kanale głosowym nie ma tego wiersza, bo prowadzi do niej dok rozmowy. Pasek wiadomości prywatnych ma ten sam wiersz nad dokiem. Na tej stronie aktywność się nie pokazuje, więc wiersz mówi **W tle**, a kliknięcie wraca na stronę serwera, gdzie aktywność jest widoczna.

Aktywność na kanale głosowym stoi na scenie rozmowy, jak w kliencie WWW. Uruchomienie albo dołączenie otwiera widok rozmowy. Osoby z rozmowy są w jednym rzędzie pod aktywnością. Jej przyciski są na pasku rozmowy. Po lewej jest nazwa z liczbą osób w środku i prowadzącym, przełącznik dźwięku gry i **Ustawienia aktywności**. Po prawej jest **Wyjdź**, a u prowadzącego strzałka z jego menu. Gdy widok rozmowy ma najwyżej 920 px szerokości, te przyciski stoją w osobnym rzędzie nad paskiem. Na węższej scenie nazwa traci drugi wiersz, a **Wyjdź** napis. W trakcie aktywności pasek nie ma przycisku **Aktywności**. Wybór otwarty przez prowadzącego stoi nad sceną.

Scena jest jednym miejscem w kolejności klawisza Tab. Kliknięcie w aktywność albo Enter na tym miejscu daje jej klawiaturę. Wtedy Tab przechodzi przez jej pola, a za ostatnim wraca na scenę. Esc zawsze oddaje klawiaturę scenie i nigdy nie trafia do aktywności. **Tryb kinowy** na prawym końcu paska rozmowy, obok pełnego ekranu, zostawia na scenie samą aktywność, bez rzędu osób. Przy 920 px i mniej oba są w menu **Więcej opcji rozmowy**, jak w WWW. Esc najpierw wychodzi z trybu kinowego. Tryb kinowy należy do rozmowy, więc następna aktywność na tym kanale go zachowuje. Pełny ekran sceny pokazuje samą aktywność z jej dokiem. Gdy na scenie jest udostępniony ekran albo widok rozmowy jest zamknięty, aktywność działa dalej poza widokiem. Linia stanu rozmowy w doku mówi wtedy „{nazwa} w tle” i prowadzi z powrotem do sceny. Wyjście z rozmowy zamyka też jej aktywność.

Za nazwą na pasku, a w oknie na pasku tytułu, są przełącznik dźwięku gry i **Ustawienia aktywności**. Ustawienia mają suwak głośności gry, wyciszenie, pole **Zawsze wysuwaj dok przy krawędzi** i **Wczytaj grę ponownie**. W rozmowie mają też suwak **Głośność rozmowy** i przycisk **Ustawienia głosu i wideo**. Działają tylko u Ciebie. Nowa głośność wyłącza wyciszenie, jak w kliencie WWW. Głośność rozmowy to ta sama wartość co w ustawieniach głosu. Zapisuje się od razu po puszczeniu suwaka albo po kroku strzałką, jak w kliencie WWW, i to tylko ona: inne niezapisane zmiany w ustawieniach głosu czekają na **Zapisz lokalnie**. **Ustawienia głosu i wideo** otwierają ustawienia dźwięku rozmowy w miejscu sceny, jak **Więcej ustawień dźwięku** na pasku rozmowy. Po ich zamknięciu aktywność wraca na scenę. Schowana aktywność działa dalej i gra z ustawioną głośnością.

Aplikacja rysuje stan aktywności nad nią, w każdym trybie. **Ponowne łączenie…** i ostrzeżenia pokoju stoją u góry. Gdy aktywność się wczytuje, w jej miejscu jest **Wczytywanie…**. Po 20 sekundach bez wczytania karta mówi, że aktywność nie odpowiada. Aktywność, której nie udało się wczytać, pokazuje powód oraz przyciski **Wczytaj grę ponownie** i **Wyjdź**. Miejsce w aktywności zostaje do czasu wyjścia. Na pełnym ekranie przy dolnej krawędzi pojawia się mały dok z wyjściem z pełnego ekranu i wyjściem z aktywności. Aktywność może zająć dolną krawędź dla siebie; wtedy wskaźnik nie wysuwa doku, a dociera do niego tylko klawiatura. Zaznaczone **Zawsze wysuwaj dok przy krawędzi** wysuwa go mimo to. Ten wybór zostaje na komputerze. Quiz krawędzi nie zajmuje. Esc wychodzi z pełnego ekranu, zamyka ustawienia lub menu albo oddaje klawiaturę czatowi. Esc nie kończy aktywności i nigdy nie trafia do niej samej. Tab przechodzi przez aktywność, a za jej ostatnim polem przechodzi na pasek. Okno leży nad wyborem emoji, GIF-ami, podpowiedziami i kartą osoby, więc działa, gdy te są otwarte. Aktywność w pokoju nie przyjmuje kliknięć ani klawiszy, dopóki coś z tego na nią zachodzi. Czytnik ekranu dostaje wybór aktywności, oba pytania, okno, pasek i wnętrze quizu; opisuje to [dokument o czytnikach](accessibility.md).

**Wyjdź** i **Zamknij** zamykają aktywność od razu, bez pytania. Wynik żądania wyjścia pojawia się na chwilę u dołu okna. Naraz działa jedna aktywność, a uruchomienie kolejnej zamyka poprzednią.

## Prowadzący

Prowadzi osoba, która uruchomiła aktywność na kanale. Tylko ona widzi przy **Wyjdź** strzałkę z poleceniami **Zmień aktywność** i **Zakończ dla wszystkich**. To menu mówi też, kto przejmie prowadzenie po jej wyjściu: osoba, która jest w środku najdłużej. Gdy w środku nie ma nikogo innego, wyjście kończy aktywność. Zakończenie dla wszystkich trzeba potwierdzić. Gdy prowadzący wyjdzie w trakcie rundy, pasek pokazuje nowego prowadzącego, a odpowiedzi zostają.

**Zmień aktywność** otwiera wybór dla tego kanału. Na górze jest to, co trwa, z osobami w środku i przyciskiem **Wróć**. Karta trwającej aktywności też wraca do niej. Inna karta najpierw pyta, czy zamienić jedną aktywność na drugą: stara zakończy się u wszystkich na kanale, a w jej miejsce uruchomi się nowa. Po potwierdzeniu klient prosi serwer o zamianę. Stara aktywność znika bez komunikatu, a nowa staje na scenie. Zamiany nie zrobi nikt poza prowadzącym. Gdy prowadzenie przejdzie na kogoś innego, zanim serwer odpowie, karta pokazuje odmowę, a dotychczasowa aktywność trwa dalej. W trakcie zamiany karty nie mają przycisku **Solo**.

## Quiz

Quiz wygląda jak przykład Orbita w kliencie WWW: nazwa i wynik, pytanie, przycisk na każdą odpowiedź i lista grających. Odpowiadasz kliknięciem, klawiszem z numerem odpowiedzi albo Tabem i Enterem. Drużyna odpowiada wspólnie. Serwer przyjmuje pierwszą odpowiedź na aktualne pytanie. Po ostatnim pytaniu **Zagraj ponownie** zaczyna rundę od nowa. Po zakończeniu rundy klient próbuje zapisać najlepszy wynik na Twoim koncie. Wynik należy do aktywności i jest wspólny dla obu trybów.

Klient odświeża pokój po zdarzeniu `ActivityRoomUpdate` z bieżącej sesji i co dwie sekundy bez zmian. Co 10 sekund, jak klient WWW, odnawia miejsce listą aktywności, także w trybie dla mnie. Serwer zwalnia miejsce po minucie bez odnowienia. Zdarzenie `VoiceActivityChanged` sprawdza, kto prowadzi, bez automatycznego dołączania do gry.

## Utrata połączenia i inne urządzenia

Po zerwaniu połączenia nad aktywnością pojawia się **Ponowne łączenie…**, a quiz blokuje odpowiedzi. Przez 45 sekund klient ponawia odczyt na tym samym miejscu, razem z zapisem odpowiedzi wysłanej przed awarią. Gdy połączenie wróci, gra toczy się dalej. Gdy nie wróci, aktywność zamyka się z informacją, że miejsce wygasło.

Ponowne otwarcie tej samej aktywności na innym urządzeniu przejmuje Twoje miejsce. Poprzednie urządzenie zamyka ją z informacją, że miejsce przejęło inne urządzenie. Gdy aktywność zakończy ktoś inny, zobaczysz, że została zakończona. Po nagłym zamknięciu procesu miejsce może pozostać zajęte do wygaśnięcia sesji na serwerze.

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

## Strony pakietów

Pakiet HTML i JavaScript, czyli aktywność bez deklaracji `[native:…]`, działa w aplikacji tylko wtedy, gdy obok niej jest silnik aktywności: program `stellarr-engine-helper` i katalog `engine` z biblioteką `libcef.so`, a w Windows program `stellarr-engine-helper.exe` z plikami `stellarr-engine-helper.dll` i `chrome_elf.dll` obok oraz katalog `engine` z biblioteką `libcef.dll`. Zmienne `STELLARR_ENGINE_HELPER` i `STELLARR_ENGINE_DIR` z bezwzględną ścieżką wskazują je w innym miejscu. Instalator dla Windows, wersja przenośna, AppImage oraz pakiety deb i rpm mają silnik w sobie, w deb i rpm w katalogu `/usr/lib/stellarr/engine`. Bez silnika karta takiej aktywności mówi, że działa ona tylko w kliencie WWW, a quiz działa jak dotąd.

Silnik to Chromium bez własnego okna, w osobnym procesie. Aplikacja uruchamia go przy otwarciu strony i zamyka razem z aktywnością, przy wylogowaniu i przy zamknięciu aplikacji. Gdy aplikacja zostanie zamknięta siłą albo ulegnie awarii, silnik kończy pracę w ciągu sekundy. Strona wczytuje się pod adresem instancji, w ramce z tymi samymi `sandbox` i `allow` co w kliencie WWW. Aplikacja pokazuje jej obraz w oknie, w pokoju, na scenie rozmowy i na pełnym ekranie, a pasek, dok i stany rysuje nad nim sama. Schowana strona działa dalej z pełną szybkością, jak w kliencie WWW, tylko nie jest rysowana. Odczyty i zapisy pokoju, wspólne pliki i GIF-y strona zleca aplikacji, która wykonuje je na Twojej sesji. Ciasteczka i tokeny konta nie trafiają do silnika. Pobrany plik trafia do folderu Pobrane, a aplikacja podaje jego nazwę. Strona może zająć dolną krawędź pełnego ekranu, jak w kliencie WWW.

Piaskownica Chromium ogranicza, co mogą zrobić procesy strony, gdyby ktoś wykorzystał błąd w silniku. W pakietach deb i rpm silnik zawsze działa w piaskownicy. Tam, gdzie system ją ogranicza, jak Ubuntu 24.04, pakiet dodaje profil AppArmor, który na nią pozwala. Gdy system i tak jej nie da, silnik się nie uruchamia. AppImage przy każdym starcie silnika sprawdza, czy system pozwala na piaskownicę, i wtedy z niej korzysta. Gdy nie pozwala, jak Ubuntu 24.04 programom bez profilu AppArmor, silnik działa bez niej. W Windows silnik zawsze działa w piaskownicy. `stellarr-engine-helper.exe` to program startowy CEF: ustawia piaskownicę, a potem wczytuje `stellarr-engine-helper.dll` ze swojego katalogu, dlatego te pliki i `chrome_elf.dll` muszą leżeć razem. Procesy, które wykonują tam kod stron, mają poziom integralności **Untrusted** i ograniczony token, a proces GPU poziom **Low**. Główny proces silnika i proces sieci działają bez piaskownicy, tak jak domyślnie w Chromium. Sprawdzisz to w programie Process Explorer z pakietu Sysinternals: w menu **View › Select Columns** zaznacz **Integrity Level** i rozwiń `stellarr-desktop.exe`. Strony rysują procesy `stellarr-engine-helper.exe` z `--type=renderer` w wierszu polecenia. Menedżer zadań nazywa procesy silnika **CEF Bootstrap Application**.

Z piaskownicą i bez niej silnik działa w osobnym procesie i nie ma portu zdalnego debugowania ani rozszerzeń, a strona:

- trzyma ciasteczka, swoje dane i pamięć podręczną tylko w pamięci, więc nic z nich nie zostaje na dysku,
- nie wyprowadzi głównego okna poza stronę instancji i nie otworzy nowego okna,
- dostaje tylko te uprawnienia, które daje jej ramka w kliencie WWW, a samego mikrofonu, kamery ani obrazu ekranu nie dostaje nigdy, także po Twojej zgodzie na poziom mikrofonu,
- nie czyta plików komputera, także przez adresy `file://`.

Strona dostaje klawiaturę po kliknięciu w nią, po Tabie albo, na scenie, po Enterze na miejscu aktywności. Polskie znaki i metoda wprowadzania działają. Esc zawsze należy do aplikacji. Gdy silnik się nie uruchomi albo przestanie działać, w miejscu strony jest powód i **Wczytaj grę ponownie**.

Strona dostaje klawisz w chwili naciśnięcia, a jego puszczenie w chwili puszczenia, razem z miejscem klawisza na klawiaturze (`event.code`), w Windows tak samo jak w Linuksie, więc gry liczące czas przytrzymania i sterowanie WASD działają przy każdym układzie. Przytrzymany klawisz powtarza się jak w przeglądarce. Gdy strona straci klawiaturę albo okno straci fokus, strona dostaje puszczenie każdego trzymanego klawisza. Esc, wklejanie i skróty rozmowy, w tym klawisz mówienia, zostają przy aplikacji, a wklejanie wstawia tekst ze schowka systemu.

Wydanie z uprawnieniem `input.pointerLock` może zablokować wskaźnik, gdy strona ma klawiaturę i jest widoczna. Aplikacja chowa wtedy kursor, trzyma go w oknie i przekazuje stronie same przesunięcia. Esc albo przejście do innego okna zwalnia wskaźnik. Rozwijane listy `<select>` otwierają się na obrazie strony i działają myszą i klawiaturą. Gdy strona sama poprosi o pełny ekran, aktywność przechodzi na pełny ekran aplikacji, a gdy strona go opuści, wraca do poprzedniego widoku. Wyjście z pełnego ekranu w aplikacji kończy też pełny ekran strony. Tekst, który strona skopiuje skrótem, przez `execCommand` albo `navigator.clipboard`, trafia do schowka systemu, jeśli strona ma klawiaturę, a Twoje ostatnie kliknięcie lub klawisz były najwyżej 5 sekund wcześniej. `navigator.clipboard` wymaga, jak w kliencie WWW, uprawnienia `clipboard.write`. Do schowka trafia sam tekst, najwyżej 1 MiB.

Wydanie z uprawnieniem `media.microphoneLevel` może poprosić o poziom Twojego mikrofonu, czyli liczbę od 0 do 1 dwadzieścia razy na sekundę, bez dźwięku. Aplikacja pyta Cię o to kartą nad całym oknem, także na pełnym ekranie, za każdym razem, gdy gra prosi. Enter i Esc odmawiają. Pytanie bez odpowiedzi znika po minucie. Po zgodzie obok ustawień gry i w doku pełnego ekranu jest przycisk **Wyłącz poziom mikrofonu**, a ustawienia gry mają listę **Gra może korzystać z**. W rozmowie poziom pochodzi z mikrofonu rozmowy i wynosi 0, gdy jesteś wyciszony. Poza rozmową aplikacja otwiera na ten czas mikrofon wybrany w ustawieniach głosu. Mikrofon zamyka się od razu, gdy go wyłączysz, gdy zrobi to gra, gdy strona wczyta się ponownie albo przestanie działać i gdy wyjdziesz z aktywności. Po odłączeniu mikrofonu gra dowiaduje się, że go nie ma, i musi poprosić jeszcze raz.

Ta wersja ma granice:

- Poza rozmową dźwięk strony gra w stereo na głośniku wybranym w ustawieniach głosu. W rozmowie gra w mono, jak dźwięki rozmowy: aplikacja dokłada go do jej miksu za głośnością rozmowy, więc suwak **Głośność rozmowy** go nie zmienia, wyciszony odsłuch go nie ścisza, a tłumienie echa go słyszy. Głośność gry strona ustawia sobie sama, jak w kliencie WWW. Wyciszenie albo zero ściszają ją także wtedy, gdy strona tej głośności nie słucha.
- Silnik rysuje stronę w pikselach ekranu, tak ostro jak aplikację wokół niej, ale najwyżej 2048 pikseli na bok i 2048 × 1536 pikseli w sumie. Większe pole dostaje mniejszy obraz, rozciągnięty do pola.
- Zdarza się, że tuż po otwarciu strony silnik przysyła kilka jej obrazów i przestaje, choć strona działa. Dlatego przez 5 sekund po otwarciu strony, wczytaniu jej ramki albo zmianie rozmiaru widok, który był narysowany, a potem przez sekundę nie dostał nowego obrazu, jest zmniejszany o piksel i przywracany, najwyżej dwa razy. Skrypty takiej strony widzą wtedy dwa zdarzenia `resize`.
- Strony odtwarzają obraz i dźwięk w formatach VP8, VP9, AV1 i Opus, ale nie w H.264 ani AAC.

## Granice obsługi

Interfejs desktopowy w Rust działa na serwerach HTTPS z pakietami w tej samej domenie. Wymaga zgodności identyfikatora wydania z indeksem plików. Dla quizu pobiera wyłącznie `quiz.json` z ustalonej ścieżki sesji, bez ciasteczka konta i bez przekierowań. Pliki HTML i skrypty pakietu uruchamia tylko silnik aktywności opisany wyżej. Certyfikat zaufany na karcie **Połączenie nie jest prywatne**, na przykład samopodpisany, silnik przyjmuje tylko od instancji, której stronę otwiera, i tylko po tym, jak aplikacja połączyła się z nią z tym certyfikatem w tej sesji. Gdy instancja przedstawi inny certyfikat, silnik dostaje go dopiero po ponownym zaufaniu. Bez silnika obsługuje je wyłącznie klient WWW. Osobna domena aktywności i kamera w aktywności pozostają poza zakresem tej wersji. Odtwarzaczy osadzonych w stronie jeszcze nie sprawdzono.

Serwer udostępnia indeks plików dopiero po przydzieleniu miejsca. Klient odrzuca pakiet bez deklaracji obsługi, zanim wyśle jakiekolwiek żądanie. Quiz nie ma dźwięku, więc suwak głośności niczego w nim nie zmienia. Jeśli po uruchomieniu klient wykryje błędną deklarację, niezgodne dane lub osobną domenę, od razu wysyła żądanie wyjścia.
