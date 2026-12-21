# Boty w Stellarr Desktop

Właściciel serwera otwiera **Ustawienia serwera → Integracje → Boty**. Katalog zawiera boty sparowane na tej instancji oraz istniejące instalacje. Dodawanie aplikacji do katalogu i wydawanie tokenów dla procesów botów pozostaje w panelu instancji.

1. Przy bocie wybierz **Zainstaluj**. Sprawdź autora, operatora, adresy, wersję, polecenia i typy argumentów. Uprawnienie `commands.respond` pozwala botowi odpowiadać na polecenia. Operator dostanie przesłane argumenty. Nie wpisuj haseł ani kluczy.
2. Włącz kanały tekstowe przełącznikami. Przy nowej instalacji wszystkie są wyłączone. Sprawdź serwer, operatora i kanały, a następnie wybierz **Zainstaluj**.
3. W **Zarządzaj** przełączniki kanałów i **Zapisz kanały** pozwalają odebrać dostęp do wszystkich kanałów bez usuwania instalacji. Nowego operatora i nową wersję przyjmuje się osobno: **Przyjmij nowego operatora** i **Przyjmij wersję**. Przed zapisem aplikacja ponownie sprawdza katalog. Jeśli lista się zmieniła, panel wczytuje ją ponownie i trzeba jeszcze raz przejrzeć dane.
4. **Odinstaluj** usuwa instalację z bieżącego serwera po potwierdzeniu. Poprzednie odpowiedzi pozostają w historii.

Na kanale tekstowym wpisz `/` w polu wiadomości albo wybierz **/ Polecenia botów** w menu **+**. Wybierz polecenie i wypełnij pola z gwiazdką. Dla wartości logicznych wpisz `tak` lub `nie`. Po wysłaniu wybierz **Sprawdź wynik**, jeśli bot jeszcze przetwarza polecenie.

## Webhooki przychodzące

W **Ustawienia serwera → Integracje → Webhooki**, w części **Nowy webhook**, wpisz nazwę, wybierz kanał tekstowy i wybierz **Utwórz webhook**. Po utworzeniu lub wymianie adresu karta pokazuje go z ukrytą końcówką. Tylko wtedy możesz go skopiować. Zamknięcie karty lub przejście do innego panelu kończy dostęp. Każdy posiadacz adresu może publikować na tym kanale. Przekaż go wyłącznie zaufanej usłudze i wyczyść historię schowka. Podczas udostępniania ekranu w aplikacji kopiowanie jest zablokowane.

Jeśli adres zaginął lub wyciekł, wybierz **Wymień adres** i zaktualizuj integrację. Potwierdzenie wymiany lub usunięcia unieważnia stary adres.
