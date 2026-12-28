# Etap 09 · Adapter systemowy BLE

[Adapter](../src/transport/ble.rs) korzysta z btleplug 0.13.6 przez BlueZ
na Linuksie i WinRT na Windows. Typy biblioteki pozostają w module transportu.
Okno Slint nie inicjuje skanowania. Do prób służy osobny
[program diagnostyczny](../examples/ble_probe.rs).

## Próba na żądanie

Wymagany jest włączony adapter. Na Linuksie potrzebny jest również dostęp
do systemowej magistrali D-Bus i działającej usługi BlueZ.

```sh
cargo run --locked --example ble_probe
cargo run --locked --example ble_probe -- --cancel
cargo test --locked --lib drop_during_real_scan -- --ignored
```

Pierwsze polecenie skanuje przez 10 s i podaje liczby wpisów bez nazw
i adresów. Drugie anuluje skan po 2 s. Trzecie zwalnia aktywny skaner
i czeka na zakończenie sprzątania. Test sprzętowy jest domyślnie pomijany.
Na Linuksie stan można śledzić przez `bluetoothctl show` w drugim terminalu.
Pole Discovering dotyczy całego adaptera, więc inne programy również mogą
podtrzymywać skan.

Tylko dla własnego, dostępnego kontrolera można jawnie zażądać odkrycia GATT.

```sh
cargo run --locked --example ble_probe -- --gatt "MELK-OA21   A1"
cargo run --locked --example ble_probe -- --gatt "Govee_H6159_A1B2"
cargo run --locked --example ble_probe -- --dump "LEDnetWF010033C5C1F6" [--json]
```

Narzędzie `ble_probe` (od `v0.6.0` wieloprotokołowe: `fff0`, `triones`,
`magichome`, `lednetwf`, `govee`) w trybie `--gatt` weryfikuje zgodność usług
i charakterystyk dla dowolnego rozpoznanego sterownika, a w trybie `--dump`
(opcjonalnie `--json`) generuje zanonimizowany zrzut wszystkich odkrytych usług
i charakterystyk GATT (bez adresów MAC i bez pełnych nazw prywatnych) — również
dla nieobsługiwanych jeszcze modeli. W przykładzie są trzy spacje przed `A1`,
zgodnie z nazwą odczytaną na sprzęcie w [Etapie 10](control.md). Program wymaga dokładnej nazwy z pominięciem wielkości liter ASCII,
jednego pasującego wpisu, bieżącej obserwacji i rozpoznania profilu.
Nazwa sama w sobie nie uwierzytelnia urządzenia. Program pomija urządzenie
zgłoszone jako już połączone. Limity wynoszą 15 s na połączenie, 20 s na
odkrycie usług i 5 s na rozłączenie. Po próbie połączenia program podejmuje
próbę rozłączenia także przy błędzie. Nie zapisuje charakterystyk ani nie
włącza powiadomień. Zgłasza brak aktywnego adaptera, odmowę dostępu
lub szczegółową przyczynę odrzucenia GATT, o ile system ją udostępnia.

## Przebieg

- Jedna instancja BleAdapter wybiera pierwsze aktywne radio i rezerwuje je
  na jeden skan. Identyfikator adaptera i PeripheralId stanowią wymienne
  powiązanie. Link wymaga zgodności obu pól.
- Przed startem skaner zapamiętuje znane identyfikatory i otwiera jeden
  strumień zdarzeń. Filtr usług jest pusty. BlueZ może odtworzyć znane
  wpisy jako zdarzenia odkrycia i listy usług. Sam taki wpis nie potwierdza
  obecności urządzenia.
- [Kolektor](../src/app/scan.rs) scala advertisement_name i local_name
  w osobnych polach, zachowuje ostatnie niepuste wartości i uzupełnia dane
  reklamy. Po zatrzymaniu odczytuje listę jeszcze raz, aby uzupełnić
  późne nazwy. Wpis z pamięci nie usuwa informacji o bieżącej obserwacji.
- Wywołujący przekazuje tymczasowy skaner bezpośrednio do collect.
  Należy zasygnalizować anulowanie i poczekać na wynik. Zatrzymanie
  i końcowy odczyt mają osobne limity po 5 s. Przy błędzie lub anulowaniu
  kolektor pomija końcowy odczyt. Przy porzuceniu aktywnego skanera
  Tokio podejmuje ograniczoną czasowo próbę zatrzymania. Wyłączenie
  środowiska wykonawczego lub błąd systemowy może uniemożliwić sprzątanie.
- [Profil fff0](fff0-identification.md) wymaga zapisywalnego FFF3 w FFF0.
  Link sprawdza usługę, charakterystykę i właściwości dla żądanej operacji.
  Reklamowane UUID nie zastępują odkrywania GATT. Przy rozłączeniu Link
  usuwa zachowany układ usług i strumień powiadomień.

## Weryfikacja lokalna

| Zakres | Wynik |
|---|---|
| Linux, BlueZ | Pełny skan, anulowanie i porzucenie skanera. Przy bezczynnym adapterze w każdej próbie Discovering zmieniło się z no na yes i wróciło do no. |
| Niedostępny stos | Proces z nieistniejącym adresem D-Bus zakończył się kodem 1 i komunikatem o adapterze oraz usłudze. Nie wyłączano fizycznego radia. |
| Błędy i timeouty | [Testy kolektora](../tests/scan.rs) obejmują awarie startu, odczytu i zatrzymania, zawieszenie operacji i późną nazwę. [Testy profili](../tests/fff0_profiles.rs) sprawdzają odrzucenie niewłaściwego GATT. |
| Windows x86_64 MSVC | Kompilacja skrośna cargo-xwin i testy bez sprzętu pod Wine dla Software oraz FemtoVG. Brak natywnej sesji Windows do sprawdzenia radia, skanowania, anulowania i GATT przez WinRT. |
| Fizyczne GATT | W trzech pełnych skanach BlueZ nie było nazwy pasującej do fff0. Odkrycie FFF0/FFF3 potwierdzono później w [Etapie 10](control.md). |

Dla każdego renderera na Linuksie przeszły 64 testy, w tym dwa testy
dokumentacji. Osobno uruchomiono test sprzętowy zwolnienia skanera dla
obu wariantów. Dla każdego wariantu MSVC uruchomiono pod Wine 62 testy
jednostkowe i integracyjne bez testu sprzętowego (`--lib --tests`).
