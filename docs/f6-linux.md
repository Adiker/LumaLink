# F6 · Linux / BlueZ

Próba 20.12.2026, LumaLink `397d043`, Slint Software, osobna konfiguracja
w Xvfb. Panel korzystał z systemowego BlueZ 5.88 na EndeavourOS
(7.3.8-3-salkim-zen3 x86_64) i fizycznego CSR8510 A10 (USB 0a12:0001,
bcdDevice 8891). Model docelowy MELK-OA21 A1, firmware nieznany.
[Macierz wyników](f6.md) dotyczy tej wersji aplikacji.

## Przebieg i obserwacje

- Dwa skany z panelu bez przeglądarki nie wykryły kontrolera.
  Podczas drugiego btmon zarejestrował 97 zdarzeń LE Advertising Report,
  bez nazwy MELK. Liczby zdarzeń nie są liczbami unikalnych urządzeń.
- Po potwierdzonym przez operatora odłączeniu i przywróceniu zasilania
  oraz wyłączeniu Bluetooth telefonu kolejne skany nie wykryły MELK.
  W tej pierwszej próbie nie było jeszcze aktywnego połączenia.
- Po ponownej enumeracji adaptera skan w otwartej aplikacji oraz skan
  po restarcie LumaLink nie wykryły taśmy. W oknie drugiej próby HCI
  zarejestrował 99 zdarzeń reklamowych bez nazwy MELK.
- Po zmianie położenia sprzętu HCI wykazał pełną nazwę `MELK-OA21   A1`.
  Podczas odzyskiwania widoczności równolegle działał skan LE bluetoothctl.
  Pierwsze połączenia przy 420 ms zakończyły się m.in. HCI 0x08 i 0x3e.
  Na czas dalszych prób za zgodą operatora zmieniono początkowy limit
  nadzoru LE na 2000 ms. HCI pokazał późniejszą aktualizację do 1000 ms.
  Zdarzały się dalsze zerwania połączenia, także po próbie mikrofonu.
  Nie ustalono przyczyny ani konieczności zmiany limitu.
- BlueZ udostępnił FFF3 w FFF0 z flagami `read` i `write-without-response`.
  Po utracie łącza powtórzono sekwencję. Operator potwierdził brak zmiany
  światła przy połączeniu, włączenie, rozjaśnienie, pomarańczowy #FF7020,
  przyciemnienie do 25% i wyłączenie. HCI pokazał pięć ATT Write Command.
- Operator rozpoznał oba efekty, 199 (7-Color Gradual) i 202 (G-C Gradual).
  Pierwsze porównanie tempa było niejednoznaczne. Powtórzenie na 199
  z wartościami 2% i 100% (bajty 02 i 64 hex) dało wyraźną różnicę.
- Candlelight #4 (`7e 05 31 04 07 ff ff 01 ef`) przypominało światło świecy.
  Mikrofon reagował na klaśnięcia i przestał po wyłączeniu. Operator
  zauważył zmianę czułości 98% → 6% i zmianę efektu po przywróceniu 98%
  i przełączeniu EQ 0 → 88. Nie badano pozostałych ID ani innych modeli.
- Po wyłączeniu światła i ręcznym rozłączeniu HCI potwierdził zakończenie
  przez hosta (0x16). Ponowne połączenie nie spowodowało zapisów,
  taśma pozostała zgaszona.
- Operator odłączył zasilanie podczas aktywnej sesji. O 11:00:34 HCI
  odnotował 0x08, panel zgłosił utratę połączenia i zablokował sterowanie.
  Początkowo widać było tylko wpis z pamięci systemu. Po powrocie zasilania
  zwykły skan LumaLink zarejestrował w HCI 25 wystąpień pełnej nazwy.
  Po ręcznym połączeniu nie było automatycznych zapisów. Wysłano włączenie,
  #00FF00 i wyłączenie. Operator potwierdził zielone światło i wyłączenie.

## Wznowienie i restart

- Jądro potwierdziło uśpienie do RAM w trybie `deep` od 11:02:38 do
  11:03:15. Licznik udanych uśpień wzrósł z 0 do 1. HCI wskazał zamknięcie
  łącza na czas uśpienia. Po wybudzeniu system odtworzył połączenie LE,
  panel pokazał utratę sesji. Nie odtworzono poleceń.
- **Powrót wyłącznie z panelu nie zadziałał w wersji `397d043`.** Skan pokazał
  wpis z pamięci, a próba połączenia dała „Urządzenie zajęte”. Zgodnie z ochroną
  w [Bluetooth::prepare](../src/control.rs) aplikacja nie przejmowała
  połączenia zastanego w systemie. Po ręcznym rozłączeniu wyłącznie
  badanego OA21 w BlueZ kolejny skan wykazał 19 wystąpień nazwy w HCI.
  Bez restartu aplikacji udało się połączyć, włączyć, wysłać #AF00FF
  i wyłączyć. Operator potwierdził fiolet i wyłączenie.
- **Ponowna próba 25.12.2026 (`0982b78`, Slint Software, `960×660 @ 100%`):**
  po aktywnym sterowaniu (efekt #52, płynna regulacja szybkości w trybie
  *Wysyłaj na żywo*) i uśpieniu komputera, po wybudzeniu panel zgłosił utratę
  połączenia bez odtwarzania poleceń. Pojedyncze kliknięcie **Połącz**
  w panelu LumaLink przywróciło gotowość GATT (`FFF0 / FFF3 · WithoutResponse`)
  od razu, bez ręcznego użycia `bluetoothctl`. Zanonimizowany eksport raportu
  z zakładki **Diagnostyka** potwierdził brak nazw własnych i adresów BLE.
- Po zamknięciu panelu HCI potwierdził rozłączenie. Do izolowanej
  konfiguracji z zapisanym OA21 dodano testową scenę lokalną F6 Blue.
  Po restarcie LumaLink skan wykrył taśmę, zachował alias i pozwolił
  połączyć się bez zapisów. Dopiero uruchomienie sceny z panelu wysłało
  kolejno włączenie, jasność 40% i #0060FF. Wynik w panelu 1/1,
  operator widział niebieskie światło, a następnie ręczne wyłączenie.
- Po zamknięciu aplikacji sprawdzono brak skanowania i połączenia
  z OA21. Przywrócono i odczytano pierwotny limit 420 ms.
  Nie testowano grupy wielu fizycznych kontrolerów.

## Wcześniejszy punkt odniesienia

W [Etapie 10](control.md) sprawdzono na tym modelu FFF0/FFF3,
ATT Write Command bez odpowiedzi, zasilanie, RGB (255, 112, 32),
jasność 25% i ręczne ponowne połączenie bez zapisów. Użytkownik potwierdził
reakcję taśmy. Tamta próba obejmowała tymczasową zmianę limitu nadzoru LE.
Nie przenosimy jej wyników do bieżących pól F6.
