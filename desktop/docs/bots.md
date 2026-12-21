# Boty w Stellarr Desktop

Właściciel serwera może otworzyć **Ustawienia → Właściciel · boty i webhooki → Boty serwera**. Katalog zawiera boty sparowane na tej instancji oraz istniejące instalacje. Dodawanie aplikacji do katalogu i wydawanie tokenów dla procesów botów pozostaje w panelu instancji.

1. Wybierz bota. Sprawdź autora, operatora, adresy, wersję, polecenia i typy argumentów. Uprawnienie `commands.respond` pozwala botowi odpowiadać na polecenia. Operator dostanie przesłane argumenty. Nie wpisuj haseł ani kluczy.
2. Wybierz kanały tekstowe. Przy nowej instalacji wszystkie są domyślnie odznaczone. Wybierz **Dalej**, sprawdź serwer, operatora i listę kanałów, a następnie **Zainstaluj**.
3. **Zmień kanały** pozwala odebrać dostęp do wszystkich kanałów bez usuwania instalacji. Zmiana operatora i przyjęcie nowej wersji wymagają oddzielnych potwierdzeń. Przed zapisem aplikacja ponownie sprawdza katalog. Jeśli lista się zmieniła, wróć do ustawień i ponownie przejrzyj dane.
4. **Odinstaluj…** usuwa instalację z bieżącego serwera po potwierdzeniu. Poprzednie odpowiedzi pozostają w historii.

Na kanale tekstowym otwórz **Ustawienia → Polecenia botów**. Wybierz polecenie i wypełnij pola z gwiazdką. Dla wartości logicznych wpisz `tak` lub `nie`. Po wysłaniu wybierz **Sprawdź wynik**, jeśli bot jeszcze przetwarza polecenie.

## Webhooki przychodzące

W **Ustawienia serwera → Integracje → Webhooki**, w części **Nowy webhook**, wpisz nazwę, wybierz kanał tekstowy i wybierz **Utwórz webhook**. Po utworzeniu lub wymianie adresu karta pokazuje go z ukrytą końcówką. Tylko wtedy możesz go skopiować. Zamknięcie karty lub przejście do innego panelu kończy dostęp. Każdy posiadacz adresu może publikować na tym kanale. Przekaż go wyłącznie zaufanej usłudze i wyczyść historię schowka. Podczas udostępniania ekranu w aplikacji kopiowanie jest zablokowane.

Jeśli adres zaginął lub wyciekł, wybierz **Wymień adres** i zaktualizuj integrację. Potwierdzenie wymiany lub usunięcia unieważnia stary adres.
