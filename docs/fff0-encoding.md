# Etap 06 · Kodowanie fff0

[Koder](../src/protocol/fff0/encoder.rs) zamienia polecenia w uporządkowane
ramki po 9 bajtów. Wybiera profil z nazwy BLE rozpoznanej w [Etapie 05](fff0-identification.md).
Nie wykonuje operacji GATT, nie zmienia stanu urządzenia ani nie odmierza
odstępów między zapisami. Połączenie nie wymaga ramki inicjalizacyjnej.

## Dwa poziomy wywołań

W aplikacji należy użyć `Encoder::encode`. Sprawdza wyjście, możliwości
profilu i klucze efektów. Przykładowo MELK-OA21 A1 odrzuca W i CT.
Polecenie efektu z opcjonalną szybkością zwraca najpierw szybkość, potem
wybór trybu. Błąd nie zwraca częściowego zestawu. Włączenie mikrofonu,
czułość i wybór profilu dźwiękowego są osobnymi operacjami.

`encode_wire` odtwarza bezpośrednie wywołania TypeScript z [wzorców](fff0-vectors.md).
Pomija sprawdzenie dostępności W i CT, ogranicza procenty do 0–100,
a składowe RGB i profil EQ do 0–255. Zaokrągla kanały niezależnie,
NaN i nieskończoności zastępuje zerem. Dla źródeł mic i music koduje
ten sam numer EQ. Rozróżnia brak inicjalizacji i brak obsługi własnej
sekwencji kolorów. Nazwa zawierająca INTRO zmienia bajt włączenia na FF.

## Katalogi

[Katalog](../src/protocol/catalog.rs) rozróżnia sterownik, tabelę,
rodzaj i ID. Identyfikator 135 daje inne polecenia MELK i Lotus.
Scena sprzętowa MELK 5 ma kod 31 hex, a zwykły efekt 5 ma kod 03 hex.
Profil dźwiękowy wykorzystuje osobny rodzaj Sound i ustawia bit 0x80.

[Generator](../scripts/fff0/export.mts) pobiera nazwy, grupy i kolejność
z oryginalnego effects.ts przez funkcję effects sterownika z rewizji
`71b1f0425bdd387911a0fcf406cb6d70982091db`. [Dane Rust](../src/protocol/catalog_data.rs)
są częścią biblioteki. Testy porównują wszystkie wpisy z wcześniej
zapisanymi wzorcami. Aplikacja nie wczytuje testowych plików JSON.

## Odtworzenie odbioru

Po pobraniu zależności Cargo można wykonać testy bez sieci, Node.js i BLE.

```sh
(cd tests/fixtures/fff0 && sha256sum --check SHA256SUMS)
cargo test --frozen --test fff0_encoder --test fff0_vectors -- --nocapture
```

- F3. Test `rust_matches_every_typescript_byte_and_status` tworzy każdy
  wynik od nowa na podstawie nazwy i wywołania. Porównanie 427 przypadków
  obejmuje 429 ramek (3861 bajtów), dwa wyniki unsupported i jeden no_frames.
  [Osobne testy](../tests/fff0_encoder.rs) obejmują granice, INTRO, profile
  dźwięku obu rodzin, walidację, kolejność i konflikty ID.
- F4. Test `domain_catalog_matches_every_entry_in_order_and_in_full` przechodzi
  przez 213 efektów MELK, 28 scen i 29 efektów Lotus. Dla każdego wpisu
  sprawdza grupę, klucz, kolejność i wszystkie bajty przez API domenowe.

Wynik lokalny dla Software i FemtoVG to zero różnic. W kontrolnej kopii
zmiana bajtu RGB z 0x10 na 0x11 wywołała błąd
`ts-17 step 0 frame 0 byte 7: expected 10, got 11`.
Odbiór dotyczy zgodności z TypeScript. Reakcja sprzętu pozostaje niesprawdzona.
