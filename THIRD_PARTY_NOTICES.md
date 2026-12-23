# Komponenty zewnętrzne

LumaLink jest objęty [GPL-3.0-only](COPYING). Wykaz wersji i deklaracji
licencyjnych znajduje się w [tabeli audytu](docs/license-baseline.tsv).
[Opis audytu](docs/licensing.md) wskazuje zakres kontroli i otwarte kwestie.

## LED_UNION

Copyright (c) 2026 LED Union contributors

[Oryginalny plik LICENSE](https://github.com/chameleonbr/LED_UNION/blob/71b1f0425bdd387911a0fcf406cb6d70982091db/LICENSE)
z rewizji `71b1f0425bdd387911a0fcf406cb6d70982091db` zachowano
[bez zmian wraz z wyłączeniem gwarancji](LICENSES/LED_UNION-MIT.txt).
W Etapie 04 (18 grudnia 2026) zaadaptowano wejścia z
`src/lib/protocol/frames.test.ts` i `tools/difftest/emit_ts_frames.ts`
do [eksportera](scripts/fff0/export.mts). Z kodu `src/lib/protocol/fff0.ts`,
`types.ts` i `effects.ts` wygenerowano [wektory testowe](tests/fixtures/fff0/vectors.json).
Dodano przypadki graniczne i sekwencje, pominięto nazwy efektów.
[Rejestr przypadków](docs/fff0-vectors.md) opisuje zakres adaptacji.
Przy każdej adaptacji należy zachować nagłówki MIT oraz zapisać pierwotną
ścieżkę, rewizję, autorów, datę i zakres zmian.

## Slint

Slint Developers, Slint i slint-build 1.19.1,
[rewizja 5d235f5](https://github.com/slint-ui/slint/blob/5d235f5fbf237c74d18c1c6af4dd1821fe46acd0/LICENSE.md).
Dla wszystkich dziesięciu pakietów Slint oferujących wybór w grafie bazowym
wybrano [GPL-3.0-only](LICENSES/GPL-3.0-only.txt). Ten sam wybór obejmuje
i-slint-renderer-femtovg 1.19.1 w [alternatywnym wariancie](docs/license-femtovg-delta.tsv).

## Pozostałe noty

- [btleplug 0.13.6 i Rumble](LICENSES/btleplug-0.13.6.md) zawierają noty Nonpolynomial i wcześniejszych autorów.
- [Fragmenty Chromium w AccessKit](LICENSES/AccessKit-Chromium.txt) pochodzą z [repozytorium AccessKit](https://github.com/AccessKit/accesskit/blob/f3026222559c7f5f46d8f25cb7404de68eb149f0/LICENSE.chromium).
- Dla serde_json 1.0.157 wybrano [MIT](LICENSES/MIT.txt). Tekst pochodzi z pakietu źródłowego.
- dpi 0.1.2 wymaga zachowania [Apache-2.0](LICENSES/Apache-2.0.txt) oraz [noty MIT dla libm](LICENSES/dpi-0.1.2-LIBM-MIT.txt).
- [Dodatkowe noty cfg_aliases 0.2.2](LICENSES/cfg_aliases-0.2.2-NOTICES.md) towarzyszą źródłom tej zależności.

W Etapie 05 na podstawie tej samej rewizji `fff0.ts` przeniesiono reguły
nazw i możliwości do [modułu Rust](src/protocol/fff0.rs). Rozszerzono
eksporter o przypadki rozpoznawania nazw z `frames.test.ts` i własne
próby graniczne. [Wzorce profili](tests/fixtures/fff0/profiles.json)
zawierają wyniki funkcji `matches` i `caps`.

W Etapie 06 przeniesiono reguły kodowania z `fff0.ts` i `types.ts`
do [kodera Rust](src/protocol/fff0/encoder.rs). Z `effects.ts` tej samej
rewizji LED_UNION wygenerowano [katalogi Rust](src/protocol/catalog_data.rs)
z oryginalnymi nazwami, grupami, kolejnością i identyfikatorami.

## Zasoby i generatory

- Cantarell Regular 0.05 jest osadzony przez sctk-adwaita na Linuksie.
  Inter Variable 4.001 występuje w źródłach i-slint-common. Oba fonty
  pozostają na [SIL OFL 1.1](LICENSES/fonts-OFL-1.1.txt).
- sctk-adwaita 0.10.1 Bartłomieja Maryńczaka ma deklarację MIT.
  Dla src/lib.rs z funkcją rounded_headerbar_shape zachowujemy również
  [MPL 2.0](LICENSES/MPL-2.0.txt) ze względu na kod Snui Bryana Ndjeutchy.
  This Source Code Form is subject to the terms of the Mozilla Public
  License, v. 2.0. If a copy of the MPL was not distributed with this
  file, You can obtain one at https://mozilla.org/MPL/2.0/.
  Źródło znajduje się w vendor/sctk-adwaita-0.10.1/src/lib.rs
  w archiwum lumalink-0.1.0.tar.gz towarzyszącym pakietom.
- W pakietach ASSETS.tsv uzupełnia COMPONENTS.tsv. DEPENDENCIES.txt
  zawiera m.in. noty autorów definicji XML protokołów Wayland na Linuksie.
- Tylko AppImage używa type2-runtime. Jego źródła, źródła squashfuse
  oraz libfuse 3.15.0 z poprawką w patches/libfuse/mount.c.diff w archiwum
  runtime są dostępne obok obrazu. Biblioteka libfuse pozostaje na LGPL 2.1.
  Tekst licencji i pozostałe noty są w DEPENDENCIES.txt wewnątrz obrazu.
  Można przebudować i podmienić runtime we własnym obrazie.
