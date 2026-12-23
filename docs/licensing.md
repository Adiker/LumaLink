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

## Etap 18 · Kontrola zawartości wydania Software

- Komentarz w [sctk-adwaita](https://github.com/PolyMeilex/sctk-adwaita/blob/d5f343c45c04d4a026db57f76760819b7325db00/src/lib.rs#L717-L725)
  pojawił się w historii [ac7674a](https://github.com/PolyMeilex/sctk-adwaita/commit/ac7674aea248daa8f52c9e5b739b3f78cf59c82c).
  Porównano układ rysowania z [rectangle.rs ze Snui](https://gitlab.com/snakedye/snui/-/blob/7a7be859cebe7af4e6bbb02d5a0950b53615e771/src/widgets/shapes/rectangle.rs).
  Nie da się wywnioskować dokładnej rewizji zapożyczenia z komentarza.
  Zachowujemy MIT i stosujemy ostrożnie MPL 2.0 do pliku lib.rs. W badanym
  Snui nie znaleziono oddzielnego zastrzeżenia Exhibit B poza wzorem
  w licencji. Zostawiamy plik źródłowy bez zmian, z dostępem do niego
  w archiwum. Zobacz [MPL §§3.1–3.4](https://www.mozilla.org/en-US/MPL/2.0/).
- Wykrywanie fontów porównuje kompletne bajty TTF. Cantarell jest
  w trzech programach Linux. Inter jest w archiwum źródeł. Test nie
  wykrywa podzbiorów ani przekształconych fontów. Zachowano noty z metadanych
  obu fontów, deklarację Slint i [OFL](https://openfontlicense.org/open-font-license-official-text/).
- Dla powiązań generowanych z XML dołączamy wszystkie dostępne sekcje
  copyright z wayland-client i wayland-protocols w grafie Linux. Jest to
  nadzbiór użytych interfejsów. fullscreen-shell.xml w plasma nie ma
  takiej sekcji. Pozostaje w vendor z licencją pakietu.
- Wykaz dynamicznych zależności ELF wskazuje systemowe D-Bus i Fontconfig.
  DEB i Arch deklarują je w zależnościach. AppImage nie zawiera kopii BlueZ
  ani tych bibliotek. NSIS wymaga bibliotek Windows i VCRUNTIME140.dll.
- [Skrypt linkowania runtime](https://github.com/AppImage/type2-runtime/blob/fedfad51acc2860b2916a1eef32ba4a500ff31ef/src/runtime/Makefile)
  wskazuje dodatkowe biblioteki statyczne. ASSETS.tsv wymienia je osobno.
  Wersje pakietów Alpine pochodzą z [logu x86-64](https://github.com/AppImage/type2-runtime/actions/runs/39320578745/job/118293253809).
  Dołączamy teksty licencji oraz archiwa źródeł runtime, libfuse, squashfuse,
  musl, zlib, zstd i mimalloc. Archiwa projektów bazowych nie są kopiami
  pakietów dystrybucji z przyrostkami -rN. Rozpakuj je, zastosuj poprawkę do libfuse zgodnie
  z scripts/common/install-dependencies.sh i odtwórz runtime według BUILD.md.
  Użyj własnego runtime z opcją --runtime-file programu appimagetool.
  Przed publikacją potwierdź możliwość ponownego linkowania zmienionej
  libfuse z konkretnym zestawem wejść. Sam wykaz nie dowodzi odtwarzalności
  statycznego runtime. Podobnie podpis i licencja instalatora nie są
  potwierdzeniem uprawnień do wszystkich zasobów.

## Zmiana w Etapie 11

Względem historycznych liczb Etapu 01 tabela bazowa zawiera teraz
także `tempfile` 3.27.0 do bezpiecznej podmiany plików. Włączenie
`uuid/v4` i użycie `tempfile` wprowadza do grafu Windows także
`getrandom` 0.4.4 i `fastrand` 2.5.0, obecne wcześniej na Linuksie.
Wszystkie trzy pakiety oferują MIT lub Apache-2.0. Wybieramy MIT.
W obu wariantach renderera przybywa jeden pakiet R na Linuksie
i trzy pakiety R dla Windows. Plik Cargo.lock zawierał już te wersje.
