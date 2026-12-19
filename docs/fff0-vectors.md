# Etap 04 · Wzorce TypeScript dla fff0

Źródłem jest [LED_UNION, rewizja 71b1f0425bdd387911a0fcf406cb6d70982091db](https://github.com/chameleonbr/LED_UNION/tree/71b1f0425bdd387911a0fcf406cb6d70982091db).
Copyright (c) 2026 LED Union contributors. Zachowano [licencję MIT](../LICENSES/LED_UNION-MIT.txt).
Wzorce opisują wynik wywołania oryginalnego kodu TypeScript. Zgodność
kodera Rust oraz zachowanie urządzeń wymagają osobnych testów.

## Rejestr przypadków

[Zbiór JSON](../tests/fixtures/fff0/vectors.json) jest jednocześnie rejestrem.
Każdy wpis ma unikalny `id`, ścieżkę `source` w podanej wyżej rewizji,
nazwę urządzenia i wariant. Wszystkie wpisy są odczytywane przez
[tests/fff0_vectors.rs](../tests/fff0_vectors.rs) w teście
`every_input_has_an_explicit_result`. Poniższe grupy są rozłączne.

| Identyfikatory | Liczba | Źródło i zakres |
|---|---:|---|
| `ts-<linia>` | 22 | [frames.test.ts](https://github.com/chameleonbr/LED_UNION/blob/71b1f0425bdd387911a0fcf406cb6d70982091db/src/lib/protocol/frames.test.ts), wiersze 15–21, 25, 31, 36, 41, 72–76, 81–82, 548–553, 612. Trzy asercje RGB 74–76 dotyczą jednego wywołania. |
| `emit-*` | 48 | Wszystkie wpisy fff0 z [emitera TS](https://github.com/chameleonbr/LED_UNION/blob/71b1f0425bdd387911a0fcf406cb6d70982091db/tools/difftest/emit_ts_frames.ts). Cztery nazwy po 12 poleceń. |
| `oa21-*` | 27 | 17 odpowiedników przypadków MELK-OC oraz 10 wspólnych prób emitera dla MELK-OA21 A1. Bez W i CT. |
| `catalog-melk-*`, `catalog-scene-*`, `catalog-lotus-*` | 270 | [effects.ts](https://github.com/chameleonbr/LED_UNION/blob/71b1f0425bdd387911a0fcf406cb6d70982091db/src/lib/protocol/effects.ts), 213 efektów MELK, 28 scen sprzętowych, 29 efektów Lotus. Klucz obejmuje rodzaj i ID. Test `catalog_keys_are_unique_and_scoped` sprawdza każdą pozycję. |
| `MELK-OA21 A1-*`, `ELK-BLEDOM-*` | 46 | [fff0.ts](https://github.com/chameleonbr/LED_UNION/blob/71b1f0425bdd387911a0fcf406cb6d70982091db/src/lib/protocol/fff0.ts), próby jasności, szybkości i czułości dla 0, 1, 49.5, 99 i 100 oraz RGB i profilu dźwięku dla 0, 1, 254 i 255. |
| `white-*`, `cct-*` | 10 | Biel MELK-OW i pary ciepły/zimny MELK-OBCT, te same pięć wartości procentowych. |
| `intro-off`, `connect`, `evening`, `switch` | 4 | Wyłączenie INTRO, połączenie, jasność 25% i RGB #FF7020, sekwencja RGB → efekt → szybkość → RGB → wyłączenie. |

Rejestr dotyczy wyłącznie wyników poleceń fff0. Testy rozpoznawania nazw
i możliwości z wierszy 95–110, 303–311 i 749 opisuje [Etap 05](fff0-identification.md).
Asercje katalogowe 114–121 pokrywa pełny spis pozycji. Testy samych
funkcji pomocniczych dla NaN i Infinity nie są wywołaniami sterownika,
a te wartości nie są liczbami JSON. Pozostałe rodziny są poza zakresem.

## Format i interpretacja

Wspólne pola nagłówka obowiązują dla każdego przypadku. Kanał to `main`.
Sterownik nie przechowuje stanu między poleceniami. Stan początkowy
i końcowy są puste, czas lokalny, licznik i reklama mają wartość `null`,
a lista powiadomień jest pusta. Każda pozycja `steps` zawiera wywołanie
`call` (metoda i argumenty bez nazwy urządzenia) oraz wynik `expected`.
Dla efektu zapisano ID i opcjonalną grupę bez tekstu nazwy. W `soundMode`
kolejność argumentów to numer i źródło dźwięku. Generator wstawia nazwę
urządzenia we właściwe miejsce przy wywołaniu API TypeScript.

- `frames` zawiera uporządkowane ramki hex. W tej rewizji każda ma 9 bajtów.
- `no_frames` opisuje brak wymaganej inicjalizacji po połączeniu.
- `unsupported` oznacza brak funkcji własnej sekwencji kolorów.

Próby emitera odtwarzają również bezpośrednie wywołania W i CT bez
sprawdzania możliwości danego modelu. Przypadki z wartościami spoza
zakresu dokumentują ograniczanie i zaokrąglanie w TypeScript. Walidacja
domenowa Rust z Etapu 03 nadal odrzuca błędne wartości.

## Odtworzenie

Zwykłe testy Rust działają bez Node.js, sieci, GUI i radia po pobraniu
zależności Cargo. Polecenia uruchamiaj z katalogu projektu.

```sh
(cd tests/fixtures/fff0 && sha256sum --check SHA256SUMS)
cargo test --locked --test fff0_vectors
```

[Generator](../scripts/fff0/export.mts) wymaga Git, tar i Node.js z obsługą
TypeScript. Sprawdzono Node.js 26.15.0. Nie wymaga instalacji npm.
Generator czyta pliki przez git archive z konkretnego commita, niezależnie
od bieżącego checkoutu. Uruchamia kod tej rewizji i sprawdza oryginalną
licencję, literalne wzorce oraz wyniki emitera.

```sh
git init -q target/stage04/upstream
git -C target/stage04/upstream fetch --depth=1 https://github.com/chameleonbr/LED_UNION.git 71b1f0425bdd387911a0fcf406cb6d70982091db
node scripts/fff0/export.mts target/stage04/upstream
```

Domyślnie eksport porównuje zawartość obu plików JSON, manifestu i katalogu Rust bajt po bajcie bez zapisu.
Tylko jawne `--write` aktualizuje [katalog Rust](fff0-encoding.md), wzorce i [SHA256SUMS](../tests/fixtures/fff0/SHA256SUMS).
Każdą aktualizację należy ocenić w oddzielnej zmianie. CI weryfikuje sumę
i uruchamia testy Rust bez wykonywania kodu zewnętrznego projektu.

Aby porównać inny plik w tym samym formacie, ustaw `FFF0_CANDIDATE`.

```sh
FFF0_CANDIDATE=/path/to/candidate.json cargo test --locked --test fff0_vectors compare_export -- --exact
```

Bez tego parametru test sprawdza siedem wybranych ramek względem przykładów
z planu. Porównywarka odrzuca zmiany kontekstu, kolejności, wywołań,
statusów, liczby i długości ramek oraz dowolnego bajtu. Indeksy zaczynają
się od zera, a numer ramki liczony jest od początku przypadku.

## Wynik odbioru

Dwa niezależne eksporty dały identyczne 427 przypadków i 432 wyniki
wywołań. Zawierają 429 ramek, dwa przypadki braku obsługi i jedno
połączenie bez zapisu. SHA-256 pliku vectors.json wynosi
`0837b6686979ff291ecd1165a3e9aa921a96795822d4d620775675fbe94eebce`.
Zmiana jednego bajtu w kopii pliku zakończyła porównanie błędem
`evening step 1 frame 1 byte 5: expected 70, got 71`.
Wynik sprzętowy dla wszystkich przypadków pozostaje niesprawdzony.
