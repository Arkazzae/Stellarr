# Boty w Stellarr Desktop

Właściciel serwera otwiera **Ustawienia serwera → Integracje → Boty**. Katalog zawiera boty sparowane na tej instancji oraz istniejące instalacje. Dodawanie aplikacji do katalogu i wydawanie tokenów dla procesów botów pozostaje w panelu instancji.

1. Przy bocie wybierz **Zainstaluj**. Sprawdź autora, operatora, adresy, wersję, polecenia i typy ich opcji. **Co wysyła polecenie** mówi, co dostaje operator i czego nie dostaje. Nie wpisuj w poleceniach haseł ani kluczy.
2. W części **Kanały** zaznacz kanały tekstowe, na których bot może odpowiadać. Na początku żaden nie jest zaznaczony, a potrzebny jest co najmniej jeden. Następnie wybierz **Zainstaluj**.
3. W **Zarządzaj** zmień zaznaczone kanały i wybierz **Zapisz kanały**. Możesz odznaczyć wszystkie: bot pozostaje zainstalowany, ale nie udostępnia poleceń. Nowego operatora i nową wersję przyjmuje się osobno: **Przyjmij nowego operatora** i **Przyjmij wersję** z jej numerem. Nad przyciskiem jest lista zmian w nowej wersji i dzień, w którym poprzednia przestaje działać. Przed zapisem aplikacja ponownie sprawdza katalog. Jeśli lista się zmieniła, panel wczytuje ją ponownie i trzeba jeszcze raz przejrzeć dane.
4. **Odinstaluj** usuwa instalację z bieżącego serwera po potwierdzeniu. Poprzednie odpowiedzi pozostają w historii.

Na kanale lub w wątku wpisz `/` w polu wiadomości albo wybierz **+**. Wybierz polecenie i wypełnij jego pola; te z dopiskiem „opcjonalnie” możesz pominąć. Dla wartości logicznych wpisz `true` lub `false` albo wybierz jedno z nich z listy, którą otwiera naciśnięcie pola lub strzałka w dół. Enter wysyła. Dopóki bot nie odpowie, pod ostatnią wiadomością jest wiersz „Oczekiwanie na odpowiedź bota”, który widzisz tylko Ty. Znika, gdy bot odpowie. Gdy bot odmówi, wiersz podaje jego powód. Gdy nie odpowie na czas albo zmienią się ustawienia serwera, komenda wraca do pola wiadomości. Zamknięcie aplikacji usuwa te wiersze.

## Webhooki przychodzące

W **Ustawienia serwera → Integracje → Webhooki**, w części **Nowy webhook**, wpisz nazwę, wybierz kanał tekstowy i wybierz **Utwórz webhook**. Po utworzeniu lub wymianie adresu karta pokazuje go z ukrytą końcówką. Tylko wtedy możesz go skopiować. Zamknięcie karty lub przejście do innego panelu kończy dostęp. Każdy posiadacz adresu może publikować na tym kanale. Przekaż go wyłącznie zaufanej usłudze i wyczyść historię schowka. Podczas udostępniania ekranu w aplikacji kopiowanie jest zablokowane.

**Zmień nazwę** przy webhooku zmienia nazwę, pod którą pisze, bez wymiany adresu. Jeśli adres zaginął lub wyciekł, wybierz **Wymień adres** i zaktualizuj integrację. Potwierdzenie wymiany lub usunięcia unieważnia stary adres.
