# Etap 05 · Identyfikacja fff0

[Moduł Rust](../src/protocol/fff0.rs) przetwarza przekazane dane bez dostępu
do radia. Zakres obejmuje F1 i F2 oraz sprawdzenie struktury GATT.
Profil ma status `Experimental`. Zgodność struktury GATT nie potwierdza
działania urządzenia na sprzęcie.

## Rozpoznawanie

`identify` bada lokalną i systemową nazwę kandydata. Zachowuje źródło
i pisownię. Przy zgodnych profilach wybiera nazwę lokalną. Nie korzysta
z aliasu LumaLink ani nie wymaga reklamowania FFF0. Brak lub nierozpoznanie
nazwy daje osobny błąd. Sprzeczne warianty, możliwości, oznaczenie INTRO
lub równoczesne wskazanie BLEDIM albo LanQianTech wymagają wyjaśnienia.
Nierozpoznana skrócona nazwa nie blokuje dopasowania drugiej nazwy.

| Początek nazwy bez rozróżniania wielkości liter ASCII | Katalog | Biel | CT | Sceny sprzętowe |
|---|---|---|---|---|
| `MELK-` | MELK | `.+W` po prefiksie | `.+CT` po prefiksie | tak |
| `ELK-`, `ELK~`, `ELK_`, `XSL-`, `CLK-` | Lotus | tak | tak | nie |

`MELK-OA21 A1` nie ma osobnej bieli ani CT. `MELK-OW` udostępnia
biel, a `MELK-OBCT` udostępnia CT. Samo `MELK-CT` nie spełnia reguły.
Obie rodziny mają jedno wyjście Main, zasilanie, RGB, jasność i szybkość
0–100%, efekty, mikrofon i czułość. Żadna nie oferuje własnej sekwencji
kolorów. Model sprawdza możliwości przed użyciem polecenia.

## GATT

`verify_gatt` przyjmuje odkryte usługi z przypisanymi charakterystykami.
Wymaga pełnego UUID FFF3 w obrębie FFF0. Preferuje WRITE_WITHOUT_RESPONSE,
dopuszcza WRITE. Rozróżnia brak usługi, brak charakterystyki, nieprawidłową
usługę nadrzędną i brak prawa zapisu. FFF1 ani inny zapisywalny UUID
nie zastępują FFF3. Weryfikacja zwraca tryb zapisu lub błąd i nie wykonuje I/O.

## Odbiór

[Generator](../scripts/fff0/export.mts) uruchamia `matches` i `caps` z tej
samej [rewizji LED_UNION](fff0-vectors.md) co eksport ramek.
[profiles.json](../tests/fixtures/fff0/profiles.json) zawiera 40 nazw.
W 16 przypadkach `null` oznacza brak dopasowania. Dla 24 pozostałych
[test Rust](../tests/fff0_profiles.rs) porównuje wszystkie osiem flag.
[Drugi test](../tests/fff0_vectors.rs) weryfikuje wariant każdego z 427
przypadków Etapu 04. Bezpośrednie wywołania W i CT z emitera nie są
deklaracją możliwości. Porównanie bajtów kodera opisuje [Etap 06](fff0-encoding.md).

```sh
(cd tests/fixtures/fff0 && sha256sum --check SHA256SUMS)
cargo test --frozen --test fff0_profiles --test fff0_vectors
```

Po przygotowaniu źródeł według [instrukcji eksportu](fff0-vectors.md)
polecenie `node scripts/fff0/export.mts target/stage04/upstream` sprawdza
oba pliki JSON i manifest bez zapisu.
