# Import serwera z Discorda

W pierwszym kroku okna **Utwórz serwer** wybierz **Importuj z Discorda**. Wejście do kreatora sprawdza ostatnie zadanie zalogowanego użytkownika. Import tworzy nowy serwer. Uprawnienie do zarządzania aktualnym serwerem nie jest wymagane.

## Przed rozpoczęciem

Użyj tokenu bota z aplikacji Discord, którą administrujesz. Token otrzyma zalogowana instancja Stellarr. Przed wklejeniem sprawdź, czy ufasz jej operatorowi. Nie wklejaj tokenu do czatu. Serwer Stellarr sprawdza dostęp bota i sam komunikuje się z Discordem. Linki do portalu i zaproszenia bota od razu otwierają przeglądarkę systemową.

Desktop maskuje wpis, przechowuje token w pamięci otwartego kreatora i nie zapisuje go w historii, ustawieniach ani diagnostyce. W kolejce żądań pozostaje słabe odwołanie do tokenu. Zamknięcie kreatora przed pobraniem danych przez klienta HTTP unieważnia to odwołanie. Zamknięcie nie wycofa wysłanego żądania ani nie wyczyści systemowego schowka. Biblioteka HTTP i system operacyjny mogą przejściowo utrzymywać własne kopie.

## Zakres i potwierdzenie

1. Wybierz serwer źródłowy. Jeśli bota brakuje, dodaj go i odśwież listę.
2. Ustaw nazwę nowego serwera. Wpisz fragment nazwy kanału, aby przefiltrować listę. Nagłówek sekcji zaznacza lub odznacza jej widoczne kanały. Filtr zachowuje pozostałe zaznaczenia. Podgląd obejmuje kanały dostępne wszystkim członkom serwera Discord.
3. Wybierz samą strukturę albo historię. Kopiowanie wiadomości wymaga Message Content Intent i dostępu do odczytu historii. Po zmianie uprawnień odśwież podgląd. Datę wpisz w polu `dd.mm.rrrr` albo wybierz z kalendarza. Oznacza północ w lokalnej strefie czasowej i nie może być z przyszłości. Wątki można wyłączyć.
4. Sprawdź podsumowanie przed użyciem przycisku **Rozpocznij import**. Tab przechodzi między polami tekstowymi, Page Down i Page Up przewijają panel. Esc zamyka kreator, gdy nic nie jest właśnie wysyłane.

## Po rozpoczęciu

Po zamknięciu panelu zadanie może dalej działać na serwerze. Otwórz ponownie import, aby wrócić do ostatniego zadania konta. Gdy odpowiedź o rozpoczęciu zaginie, otwarty kreator sprawdza stan według tego samego identyfikatora. Desktop nie zapisuje identyfikatora po zamknięciu okna. Jeśli w międzyczasie na innym urządzeniu rozpoczęto kolejne zadanie, wyświetli się najnowsze.

Wznowienie i uzupełnianie brakujących plików wymagają ponownego podania tokenu. **Odrzuć niedokończony import** usuwa nieopublikowany, nieudany import od razu, bez pytania. Po publikacji można otworzyć serwer z raportu. Przy zmianie serwera obowiązuje zwykła kontrola oczekujących wysyłek i niezapisanych szkiców.

## Kontrole lokalne

Z katalogu desktop uruchom polecenia w środowisku opisanym w [przewodniku dla programistów](../DEVELOPMENT.md).

```sh
cargo test --locked --offline --workspace --lib servers::import
cargo test --locked --offline --workspace --lib preview_cost -- --ignored --nocapture
```

Testy korzystają z fikcyjnego tokenu, serwera HTTP na 127.0.0.1 i syntetycznych odpowiedzi. Pomiar obejmuje zmianę zaznaczenia i ponowne utworzenie listy dla 500 kanałów. Ustawienie STELLARR_IMPORT_PPM na istniejący katalog zapisuje tam obrazy kontrolne PPM. Testy nie potwierdzają działania na rzeczywistym koncie Discord ani w instalacji produkcyjnej. Należy osobno sprawdzić sprzętowe wejście dotykowe i nawigację z czytnikiem ekranu.
