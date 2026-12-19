# Etap 10 · Pierwsze sterowanie fff0

Uruchom `cargo run --release --locked`. Do próby z FemtoVG dodaj
`--no-default-features --features femtovg`. Okno nie wymaga działającego
Bluetooth przy starcie. Aplikacja nie używa przeglądarki.

## Obsługa jednego urządzenia

1. Włącz kontroler i rozłącz inne aplikacje sterujące. Wybierz **Szukaj**.
   Możesz anulować 10-sekundowy skan. Po jego zakończeniu lista zawiera
   rozpoznane nazwy fff0 z końcówką identyfikatora. Dopisek „pamięć systemu”
   oznacza brak bieżącej obserwacji. Taki wpis nie potwierdza zasięgu.
2. Wybierz własny kontroler i naciśnij **Połącz**. Dopiero po odkryciu
   zapisywalnego FFF3 w FFF0 pojawia się gotowość do sterowania. Samo
   połączenie nie wysyła ustawień. Nazwa urządzenia nie uwierzytelnia go.
3. **Włącz** i **Wyłącz** wysyłają pojedyncze polecenia zasilania.
   Suwaki RGB (0–255) zmieniają lokalny podgląd. Przycisk **Wyślij kolor**
   przekazuje trzy kanały jedną ramką. Suwak jasności (0–100%) ma osobny
   przycisk **Wyślij jasność**. Jasność nie skaluje kanałów RGB.
4. **Rozłącz** kończy sesję. **Połącz** tworzy nową sesję bez odtwarzania
   poleceń. Przy zmianie identyfikatora ponów skan. Wybór i wartości
   suwaków istnieją wyłącznie w bieżącym oknie.

Komunikat „Wysłano” oznacza pomyślne zakończenie zapisu przez transport.
Nie stanowi odczytu stanu światła. Połączenie lub wybór innego celu
nie powoduje wysyłania ustawień z podglądu.

## Wykonanie

[Slint](../ui/main.slint) działa w głównym wątku. [Most](../src/main.rs)
uruchamia jeden wątek z jednowątkowym środowiskiem Tokio i przekazuje
żądania przez kanał o pojemności 16. Pełny kanał daje natychmiastowy
komunikat. Wyniki trafiają do okna przez słaby uchwyt. W kolejce Slint
czeka co najwyżej jedna aktualizacja z najnowszym widokiem.

[Obsługa panelu](../src/control.rs) używa [skanera](ble.md) i
[sesji](sessions.md). Limit ważności pojedynczego polecenia to 6 s.
Strumień zdarzeń utraty połączenia jest zakładany przed łączeniem
i ograniczony do czasu życia danej sesji. Utrata połączenia lub wyłączenie
radia przywraca możliwość ręcznego połączenia po zakończeniu sprzątania.
Zamknięcie okna zamyka kanał, anuluje skan lub kończy sesję i czeka na
wątek Tokio. Nie ma automatycznego ponawiania ani zapisu konfiguracji.

## Próby

[Testy](../src/control_tests.rs) używają symulatora wyłącznie w kompilacji
testowej. Nazwa MELK-OA21 A1 pojawia się późno, bez reklamowanych usług.
BLEDIM nie trafia na listę. Test porównuje cały przebieg łączenia, odkrywania,
zapisów i rozłączania. Osobno sprawdza błędny GATT i utratę połączenia.
Test z oknem wywołuje callbacki Slint i sprawdza wynik po drugiej stronie
mostu Tokio. Wymaga pulpitu lub Xvfb.

```sh
cargo test --locked --bin lumalink
xvfb-run -a cargo test --locked --bin lumalink -- --ignored
xvfb-run -a cargo test --locked --no-default-features --features femtovg --bin lumalink -- --ignored
```

| Akcja w symulatorze | Oczekiwany zapis FFF0/FFF3 |
|---|---|
| Połącz | Brak |
| Włącz | `7E 04 04 01 00 01 FF 00 EF` |
| RGB 255, 112, 32 | `7E 07 05 03 FF 70 20 10 EF` |
| Jasność 25% | `7E 04 01 19 FF FF FF 00 EF` |
| Wyłącz | `7E 04 04 00 00 00 FF 00 EF` |
| Rozłącz i połącz ponownie | Brak |

## Wyniki lokalne Etapu 10

- Linux, Software i FemtoVG. Dla każdego wariantu przeszło 66 testów
  standardowych, osobny test callbacków w oknie Xvfb z symulatorem oraz
  osobny test zwolnienia fizycznego adaptera. Oba warianty release
  wykonały skan z okna Slint. Sprawdzono także anulowanie i zamknięcie
  okna w trakcie skanowania. BlueZ wracał do stanu `Discovering: no`.
- Windows MSVC, Software i FemtoVG. Zbudowano skrośnie obie aplikacje
  release. Pod Wine przeszły po 64 testy jednostkowe i integracyjne.
  Nie wykonano natywnej próby WinRT z urządzeniem.
- W pierwszych próbach po restarcie zasilania kontrolera
  skan z obu wariantów aplikacji oraz diagnostyka BLE nie zwróciły
  MELK-OA21 A1. BlueZ wykrywał inne urządzenia. Nie łączono się z nimi.
- W powtórnej próbie po potwierdzeniu nazwy na telefonie sprawdzono
  niezależnie BlueZ przez D-Bus. Skan LE przez 65 s bez filtra UUID
  i dodatkowy skan przez 25 s z prefiksem MELK nie wykryły tej nazwy.
  Program diagnostyczny zakończył próbę przed połączeniem GATT.
  Nie ustalono przyczyny różnicy między telefonem i komputerem.

## Diagnostyka HCI po wyłączeniu Bluetooth w telefonie

Na Linuksie sprawdzono jeden adapter USB zgłaszający się jako CSR8510 A10
z obsługą LE 1M i sterownikiem btusb. Poniższe wartości dotyczą raportów
HCI, w tym powtórzeń z tego samego urządzenia. Odpowiedzi SCAN_RSP
wchodzą do liczby raportów.

| Skan | Czas | Raporty LE | W tym SCAN_RSP |
|---|---:|---:|---:|
| BlueZ przez D-Bus, aktywny LE | 42 s | 314 | 132 |
| HCI bez filtrowania duplikatów, pasywny | 13 s | 48 | 0 |
| HCI bez filtrowania duplikatów, aktywny | 26 s | 158 | 52 |
| Ponowna próba ble_probe z rejestracją HCI | 10 s | 26 | 10 |

W tych próbach btmon nie pokazał nazwy MELK. W ostatniej próbie
sterownik przyjął aktywny skan bez ograniczenia adresów i potwierdził
jego zakończenie.

## Próba sprzętowa po zbliżeniu CSR8510 do taśmy

Po przeniesieniu tego samego adaptera bliżej kontrolera i zmianie portu
USB zwykły skan LumaLink na Linuksie wykrył urządzenie w obu wariantach
release. Nie korzystano z przeglądarki. Zmieniło się zarówno położenie,
jak i podłączenie adaptera, więc próba nie rozstrzyga, który czynnik
wpłynął na odbiór.

BlueZ podał nazwę `MELK-OA21   A1` z trzema spacjami. Panel rozpoznał
profil po prefiksie. [Diagnostyka](ble.md) z dokładną nazwą potwierdziła
FFF0/FFF3 i tryb WithoutResponse. Podanie jednej spacji w poleceniu
diagnostycznym nie dawało dopasowania.

| Próba | Obserwacja |
|---|---|
| Software, połączenie | Panel osiągnął gotowość. Do pierwszej akcji użytkownika nie było zapisu sterującego. |
| Software, polecenia z okna Slint | Włącz, RGB (255, 112, 32), jasność 25%, Wyłącz. Panel zgłosił wysłanie każdego polecenia. Ślad HCI zawiera cztery polecenia ATT Write Command na FFF3, uchwyt 0x0009. |
| Software, rozłączenie i ponowne połączenie | BlueZ potwierdził rozłączenie i kolejne połączenie. Panel wrócił do gotowości. W drugiej sesji HCI nie było zapisów. |
| FemtoVG, dodatkowe próby | Po trzech utratach połączenia podczas odkrywania usług ponowny skan i połączenie zakończyły się gotowością. W jednej z nieudanych prób HCI wskazał Connection Timeout (0x08). |

Po udanym połączeniu w FemtoVG powtórzono cztery polecenia z tabeli
i ręcznie rozłączono urządzenie. Porównanie danych zapisów przechwyconych
przez btmon z [wektorami TypeScript](../tests/fixtures/fff0/vectors.json)
dało 4 zgodne ramki, 36 bajtów i 0 różnic. Włączenie i wyłączenie
odpowiadały przypadkom `oa21-15` i `oa21-16`. RGB i jasność porównano
osobno z odpowiednimi krokami `evening`, w kolejności wybranej w panelu.
Po testach BlueZ zgłaszał brak połączenia i zakończenie skanu.

Nie ustalono przyczyny przerw w połączeniu. W czasie ponownego skanu
BlueZ raportował RSSI −73 dBm. Sam pomiar nie pozwala przypisać tych
przerw rendererowi ani adapterowi. Tryb WithoutResponse nie potwierdza
fizycznej reakcji światła.

## Odbiór sprzętowy Etapu 10 na Linuksie

**Użytkownik potwierdził działanie całej sekwencji na fizycznej taśmie
MELK-OA21 A1 i brak samoczynnego włączenia po ponownym połączeniu.**
Próbę wykonano w oknie Slint w wariancie Software z adapterem CSR8510.
Zwykły skan wykrył taśmę bez przeglądarki. Odczyt RSSI wyniósł −69 dBm.

Cztery początkowe próby zakończyły się błędem HCI Connection Timeout
(0x08). Na czas kolejnych prób tymczasowo podniesiono początkowy limit
nadzoru połączenia LE na adapterze z 420 do 2000 ms. Jedno połączenie
zerwało się po włączeniu światła. W udanej próbie HCI zarejestrował
początkowo 2000 ms, a następnie aktualizację do 1000 ms. Nie ustalono,
czy zmiana limitu była warunkiem powodzenia. Aplikacja nie zmienia tego
ustawienia. Po próbach potwierdzono przywrócenie 420 ms.

- W udanej sesji użytkownik widział włączenie, pomarańczowy kolor
  (255, 112, 32), przyciemnienie po wysłaniu 25% i wyłączenie.
  Odstęp między poleceniami wynosił około 3 s.
- Wszystkie cztery zapisy FFF3 w śladzie HCI odpowiadały bajtowo
  krokom `oa21-15`, `evening` (RGB), `evening` (jasność) i `oa21-16`.
- Po ręcznym rozłączeniu i ponownym połączeniu panel wrócił do gotowości.
  Ślad drugiej sesji zawierał zero zapisów ATT. Taśma pozostała zgaszona.
  Po zamknięciu aplikacji BlueZ potwierdził zakończenie połączenia i skanu.

Kryteria funkcjonalne Etapu 10 potwierdzono na Linuksie. Stabilność
łącza przy ustawieniach domyślnych oraz natywna próba WinRT pozostają
do sprawdzenia podczas szerszych testów sprzętowych.
