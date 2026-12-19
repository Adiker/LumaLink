# Licencje i audyt Etapu 01

Nowy kod i cały LumaLink mają licencję [GPL-3.0-only](../COPYING).
[Noty autorów](../THIRD_PARTY_NOTICES.md) wskazują zachowane teksty.
Dla Slint wybrano GPLv3. Ten wybór nie wymaga zmiany funkcji Cargo.
Przy alternatywach MIT lub Apache-2.0 preferujemy MIT. Deklaracje łączne
wymagają uwzględnienia wszystkich członów. Zapisy z ukośnikiem należy
sprawdzić w tekstach źródłowych.

## Porównanie z audytem z 18 grudnia 2026

[Tabela](license-baseline.tsv) zawiera 380 par nazwa–wersja z audytu
wariantu programowego Slint, bez pakietu lokalnego. Kolumny `linux`
i `windows-cross` pochodzą z planu. Kolumna `windows` uwzględnia
różnice narzędzi hosta opisane poniżej. FemtoVG jest poza Etapem 01.

| Host Cargo → cel x86_64 | Razem | R | B |
|---|---:|---:|---:|
| Linux → Linux GNU | 359 | 284 | 75 |
| Linux → Windows MSVC | 272 | 201 | 71 |
| Windows MSVC pod Wine → Windows MSVC | 267 | 201 | 66 |

`R` oznacza pakiet widoczny przez `cargo tree -e normal,no-proc-macro`.
`B` obejmuje pozostałe pakiety z `cargo tree -e normal,build`, a `-`
oznacza brak w grafie. Pakiet obecny w obu zbiorach liczymy raz jako R.
Wykaz opisuje aktywne zależności Cargo. Rozmiar ani zawartość gotowego
programu nie wynikają z liczby pakietów.

Przy użyciu Rust 1.100.1 i Cargo.lock oba grafy z hosta Linux zgadzają się
z audytem co do nazw, wersji, ról i deklaracji licencji. Windowsowe Cargo
1.100.1 pod Wine pomija pięć pakietów B występujących przy budowaniu
na Linuksie dla Windows. Łańcuch prowadzi przez kompilator Slint i
`fontique` do linuksowej obsługi Fontconfig.

| Pakiet i wersja | Deklaracja | Działanie |
|---|---|---|
| yeslogic-fontconfig-sys 6.0.2 | MIT | Kontrolować po stronie hosta Linux |
| dlib 0.5.3 | MIT | Kontrolować po stronie hosta Linux |
| libc 0.2.191 | MIT OR Apache-2.0 | Kontrolować po stronie hosta Linux |
| libloading 0.8.9 | ISC | Kontrolować po stronie hosta Linux |
| pkg-config 0.3.34 | MIT OR Apache-2.0 | Kontrolować po stronie hosta Linux |

Kontrolę na właściwym Windowsie wykonuje zadanie `windows-2025`.
Przy innej liście
zależności CI zgłasza różnicę. Osoba aktualizująca zależności sprawdza
ścieżkę przez `cargo tree --locked -i nazwa@wersja`, oryginalne licencje
i noty, a następnie dokumentuje decyzję i aktualizuje tabelę w tej samej
zmianie. Ponowić przy każdej zmianie Cargo.lock, funkcji lub toolchainu.

## Powtarzanie kontroli

Uruchom `python3 scripts/check_licenses.py` na każdym hoście. Na Linuksie
dodatkowo można odtworzyć porównanie skrośne przez
`python3 scripts/check_licenses.py --target x86_64-pc-windows-msvc`.
Wyniki trafiają do `target/reports/<platforma>/<renderer>/licenses.tsv`. Różnica
kończy kontrolę błędem. Sprawdzono to na kopii z celowo zmienioną
deklaracją ab_glyph 0.2.33.

## Etap 02 · FemtoVG

[Zmiany dla FemtoVG](license-femtovg-delta.tsv) zastępują odpowiednie
wiersze bazowe według nazwy i wersji. Trzy kreski w kolumnach platform
oznaczają usunięcie pakietu z aktywnego grafu. Kontrola przez
`python3 scripts/check_licenses.py --renderer femtovg` obejmuje także
zmianę roli libloading 0.8.9 na Windows. Dane z audytu zgadzają się
z 366 pakietami na Linuksie (288 R) i 281 dla Windows z hosta Linux
(208 R). Kolumna natywna Windows dla FemtoVG jest przewidywaniem do
sprawdzenia przez CI. Cztery zależności narzędzi hosta pozostają
wyłącznie po stronie Linux. libloading należy teraz do grafu R na obu
platformach. Dla i-slint-renderer-femtovg 1.19.1 wybieramy GPL-3.0-only.
Przed dystrybucją sprawdzić także noty Khronos w źródłach khronos_api
oraz generowanych powiązaniach OpenGL.

## Otwarte przed dystrybucją

- Wyjaśnić pochodzenie [fragmentu sctk-adwaita 0.10.1](https://github.com/PolyMeilex/sctk-adwaita/blob/d5f343c45c04d4a026db57f76760819b7325db00/src/lib.rs#L717-L725).
  Komentarz wskazuje możliwy związek z MPL-2.0 mimo MIT w manifeście.
  Przed wydaniem sprawdzić historię kodu i warunki jego wykorzystania
  albo wybrać wersję z wyjaśnionym pochodzeniem.
- Sprawdzić faktycznie dołączone fonty Cantarell i Inter, ich noty OFL,
  pliki XML protokołów Wayland, kod wygenerowany oraz kopie bibliotek
  systemowych, w tym D-Bus. Uzupełnić teksty licencji i autorstwo
  odpowiednio do zawartości każdej paczki.
- Porównać artefakty ze źródłami, dołączyć wymagane noty i zapewnić
  dostęp do odpowiadających źródeł oraz instrukcji budowy. Kontrola
  deklaracji Cargo nie rozstrzyga warunków dystrybucji plików.

## Zmiana w Etapie 11

Względem historycznych liczb Etapu 01 tabela bazowa zawiera teraz
także `tempfile` 3.27.0 do bezpiecznej podmiany plików. Włączenie
`uuid/v4` i użycie `tempfile` wprowadza do grafu Windows także
`getrandom` 0.4.4 i `fastrand` 2.5.0, obecne wcześniej na Linuksie.
Wszystkie trzy pakiety oferują MIT lub Apache-2.0. Wybieramy MIT.
W obu wariantach renderera przybywa jeden pakiet R na Linuksie
i trzy pakiety R dla Windows. Plik Cargo.lock zawierał już te wersje.
