# Etap 03 · Model domenowy

[Moduł model](../src/model.rs) opisuje urządzenia i zamiary użytkownika.
Nie otwiera okna, nie skanuje otoczenia i nie wykonuje poleceń.
Korzysta wyłącznie z biblioteki standardowej Rust.

## Tożsamość i stan

- Kod tworzący rekord przekazuje niezerowy, trwały identyfikator 128-bitowy.
  Odpowiada za jego unikalność i zachowanie przy odtwarzaniu konfiguracji.
  Alias, nazwa BLE i powiązanie systemowe mogą się zmienić bez zmiany ID.
  Kandydat ze skanowania ma osobną tożsamość systemową.
- Kluczem wyjścia jest para urządzenie i wyjście. Numer kanału zaczyna się od 1.
  Grupa zachowuje kolejność pierwszych wystąpień wyjść. Scena zawiera kopie
  ustawień i odrzuca powtórzenie celu.
- Stan rozróżnia ustawienia wybrane, wysłane oraz zgłoszone przez urządzenie.
  Ostatnie dwie wartości zawierają generację sesji. Ich aktualność oceni
  właściciel sesji. Udany zapis nie potwierdza stanu lampy.

## Wartości i walidacja

`Look` może opisywać zmianę samego zasilania lub jasności. Brak wartości
pozostawia pole nieokreślone. Zero jest prawidłową wartością.
Pojedynczy tryb to RGB, biel, proporcja ciepłego i zimnego kanału albo efekt
z opcjonalną szybkością. Udział zimnego kanału jest dopełnieniem ciepłego
do 100%. Model nie zakłada kalibracji w kelwinach.

`Profile::validate` i `Profile::validate_command` stosują te same ograniczenia
wyjścia. Efekt identyfikuje sterownik, katalog, rodzaj i numer. Weryfikacja
konkretnych numerów wymaga przyszłego katalogu. Profil w testach ma sztucznie
zawężone zakresy i nie deklaruje możliwości fizycznego sprzętu.

`Intent` opisuje żądanie użytkownika, a `Command` pojedynczą zmianę.
`Event` i `OperationResult` przekazują stan sesji i wyniki dla poszczególnych
celów. Przyczyna błędu jest częścią odpowiedniego wariantu wyniku.
Model nie implementuje kolejkowania, transportu, serializacji ani kodowania.

## Odbiór

[Testy integracyjne](../tests/model.rs) obejmują wartości graniczne RGB,
procenty, zakresy profilu, stabilność ID, jednakowe nazwy, niezależne wyjścia,
zmianę trybu, katalogi, grupy, sceny i wyniki częściowe. Dwa testy dokumentacji
wymagają odrzucenia przez kompilator niezgodnego typu ID i pary trybów.
Uruchom je przez `cargo test --locked --test model` i `cargo test --locked --doc`.

Od Etapu 08 moduł aplikacji korzysta z Tokio. Aby sprawdzić niezależność
samego modelu, skompiluj go i uruchom testy bez Cargo z katalogu projektu.

```sh
mkdir -p target/stage03
(cd src && printf 'pub mod model;\n' | rustc --edition 2024 --crate-name lumalink --crate-type lib -D warnings - -o ../target/stage03/liblumalink.rlib)
rustc --edition 2024 --test tests/model.rs --extern lumalink=target/stage03/liblumalink.rlib -o target/stage03/model
target/stage03/model
```
