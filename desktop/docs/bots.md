# Boty w Stellarr Desktop

Właściciel serwera otwiera **Ustawienia serwera → Integracje → Boty**. Katalog zawiera boty sparowane na tej instancji oraz istniejące instalacje. Dodawanie aplikacji do katalogu i wydawanie tokenów dla procesów botów pozostaje w panelu instancji.

1. Przy bocie wybierz **Zainstaluj**. Sprawdź autora, operatora, adresy, wersję, polecenia i typy ich opcji. **Co wysyła polecenie** mówi, co dostaje operator i czego nie dostaje. **Gdy ktoś go zawoła** jest tam wtedy, gdy bot odpowiada na swoje imię: podaje, o co bot prosi, co dostaje operator i czy bot czyta przy tym ostatnie wiadomości z kanału. **Wiadomości od bota** są tam wtedy, gdy bot prosi o możliwość publikowania bez pytania. Nie wpisuj w poleceniach haseł ani kluczy.
2. W części **Kanały, na których można go zawołać** zaznacz kanały tekstowe, na których bot może odpowiadać: na polecenia, na swoje imię i na odpowiedzi pod jego wiadomościami. Bot nie musi mieć poleceń. Zaznacz też w części **Kanały na wiadomości od bota** te, na których może sam publikować. Widać tylko te części, z których bot korzysta. Kanał zaznaczony w jednej nie jest przez to zaznaczony w drugiej. Na początku żaden nie jest zaznaczony, a potrzebny jest co najmniej jeden w którejkolwiek z nich. Bot, który chce odpowiadać członkom piszącym do niego prywatnie, nie potrzebuje żadnego. Następnie wybierz **Zainstaluj**.
3. **Zarządzaj** pokazuje, co bot może robić, gdy ktoś go zawoła. Zmień tam zaznaczone kanały i wybierz **Zapisz kanały**. Możesz odznaczyć wszystkie: bot pozostaje zainstalowany, ale nic na kanałach nie robi. Po odznaczeniu kanału bot od razu nie może na nim publikować. Nowego operatora i nową wersję przyjmuje się osobno: **Przyjmij nowego operatora** i **Przyjmij wersję** z jej numerem. Nad przyciskiem jest lista zmian w nowej wersji i dzień, w którym poprzednia przestaje działać. Przed zapisem aplikacja ponownie sprawdza katalog. Jeśli lista się zmieniła, panel wczytuje ją ponownie i trzeba jeszcze raz przejrzeć dane.
4. **Odinstaluj** usuwa instalację z bieżącego serwera po potwierdzeniu. To, co bot już opublikował, pozostaje w historii.

Na kanale lub w wątku wpisz `/` w polu wiadomości albo wybierz **+**. Wybierz polecenie i wypełnij jego pola; te z dopiskiem „opcjonalnie” możesz pominąć. Dla wartości logicznych wpisz `true` lub `false` albo wybierz jedno z nich z listy, którą otwiera naciśnięcie pola lub strzałka w dół. Enter wysyła. Dopóki bot nie odpowie, pod ostatnią wiadomością jest wiersz „Oczekiwanie na odpowiedź bota”, który widzisz tylko Ty. Znika, gdy bot odpowie. Gdy bot odmówi, wiersz podaje jego powód. Gdy nie odpowie na czas albo zmienią się ustawienia serwera, komenda wraca do pola wiadomości. Zamknięcie aplikacji usuwa te wiersze.

## Rozmowa z botem na kanale

Bota, który odpowiada na swoje imię, woła zwykła wiadomość z `@` i jego identyfikatorem. Po wpisaniu `@` boty są na liście za ludźmi, z oznaczeniem „Bot”; bot, który nie jest teraz połączony, stoi na końcu z dopiskiem „Niedostępny”. Lista mówi też, czy bot czyta ostatnie wiadomości, gdy go zawołasz. Bota woła także odpowiedź na jego wiadomość: pasek nad polem pisze wtedy „Odpowiedź zawoła bota”. Gdy konto ma tę samą nazwę co bot, `@nazwa` oznacza konto.

W wątku, w prywatnej rozmowie z inną osobą i w wiadomości zaplanowanej na później `@` nie woła bota. Nie woła go też zmiana wysłanej wiadomości.

Bot jest wśród piszących, dopóki przygotowuje odpowiedź, a odpowiedź przychodzi jako odpowiedź na Twoją wiadomość. Możesz ją usunąć. Gdy bot jest niedostępny, nie zdąży albo odmówi, pod Twoją wiadomością jest o tym notatka, którą widzisz tylko Ty. Usuwa ją **Zamknij**, a zamknięcie aplikacji usuwa wszystkie. Imię bota w wiadomości otwiera jego kartę: kto go uruchamia, jak go zawołać i czy czyta ostatnie wiadomości.

## Prywatna rozmowa z botem

Do bota, któremu właściciel serwera na to pozwolił, można napisać prywatnie. Otwórz jego kartę, naciskając jego imię w wiadomości, i wybierz **Napisz wiadomość**. Bot nigdy nie pisze pierwszy. Rozmowa jest na liście prywatnych wiadomości z oznaczeniem „Bot”.

Bot odpowiada tam na każdą wiadomość, bez `@`. Gdy przygotowuje odpowiedź, mówi o tym wiersz nad polem, a gdy nie odpowie, pod Twoją wiadomością jest taka sama notatka jak na kanale. Taka rozmowa nigdy nie jest szyfrowana od końca do końca i mówi o tym na początku: to, co w niej piszesz, trafia do operatora bota. Nie ma w niej połączeń, wysyłania na później ani poleceń bota.

Panel obok rozmowy podaje identyfikator bota i jego operatora. **Zablokuj** kończy rozmowę i zdejmuje ją z listy, a odblokowanie bota ją przywraca. Gdy bot nie może już odpowiadać, na przykład po odinstalowaniu z serwera, historię nadal można czytać, a zamiast pola jest napis „jest teraz niedostępny”. Ponownie zainstalowany bot zaczyna nową rozmowę.

## Webhooki przychodzące

W **Ustawienia serwera → Integracje → Webhooki**, w części **Nowy webhook**, wpisz nazwę, wybierz kanał tekstowy i wybierz **Utwórz webhook**. Po utworzeniu lub wymianie adresu karta pokazuje go z ukrytą końcówką. Tylko wtedy możesz go skopiować. Zamknięcie karty lub przejście do innego panelu kończy dostęp. Każdy posiadacz adresu może publikować na tym kanale. Przekaż go wyłącznie zaufanej usłudze i wyczyść historię schowka. Podczas udostępniania ekranu w aplikacji kopiowanie jest zablokowane.

**Zmień nazwę** przy webhooku zmienia nazwę, pod którą pisze, bez wymiany adresu. Jeśli adres zaginął lub wyciekł, wybierz **Wymień adres** i zaktualizuj integrację. Potwierdzenie wymiany lub usunięcia unieważnia stary adres.
