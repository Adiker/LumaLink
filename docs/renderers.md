# Etap 02 · Próba GUI z 18 grudnia 2026

**Software pozostaje domyślnym wariantem na Linuksie.** W każdej badanej
konfiguracji używał mniej pamięci rezydentnej. Przy skali 100% spełnił cel
poniżej 40 MiB we wszystkich dziesięciu próbach. Przy 150% i 200% wynik
zależał od serwera i powtórzenia. Decyzję dla Windows wstrzymano do pomiaru
na natywnym pulpicie. Ten test nie określa płynności animacji ani kosztu BLE.

## Wyniki statycznego okna

Każda komórka pamięci podaje medianę pięciu wartości P95, a w nawiasie
ich zakres od minimum do maksimum, w MiB. Ostatnie kolumny podają liczbę
prób z P95 RSS poniżej 40 MiB. [Wyniki wszystkich procesów](renderer-runs.csv)
zawierają także szczyt RSS i średnie użycie CPU.

| Serwer | Skala | Software | FemtoVG | Software < 40 | FemtoVG < 40 |
|---|---:|---:|---:|---:|---:|
| Wayland, KWin | 100% | 28,13 (28,11–31,80) | 107,18 (106,97–107,24) | 5/5 | 0/5 |
| Wayland, KWin | 150% | 32,74 (32,72–40,96) | 107,01 (106,97–107,27) | 4/5 | 0/5 |
| Wayland, KWin | 200% | 38,98 (38,84–53,54) | 107,07 (106,95–107,27) | 4/5 | 0/5 |
| X11, Xvfb | 100% | 31,04 (30,77–31,13) | 143,36 (141,52–143,72) | 5/5 | 0/5 |
| X11, Xvfb | 150% | 35,54 (35,51–35,71) | 158,75 (158,66–160,73) | 5/5 | 0/5 |
| X11, Xvfb | 200% | 42,11 (41,91–42,13) | 176,66 (174,32–176,79) | 0/5 | 0/5 |

Na Waylandzie oba przekroczenia Software wystąpiły w pierwszym powtórzeniu.
Przyczyna nie została ustalona. Przy 200% na X11 przekroczenie powtórzyło
się pięć razy. Łącznie Software spełnił cel w 23/30 prób, FemtoVG w 0/30.
Przed optymalizacją warto zmierzyć liczbę i rozmiar buforów po pierwszej
klatce i po przerysowaniu. Nie zmniejszano okna w celu osiągnięcia budżetu.

Największa średnia CPU procesu w pojedynczej serii wyniosła 0,00667%
jednego rdzenia, poniżej celu 0,5%. Rozdzielczość zegara CPU to 10 ms.
Wartość zerowa oznacza brak naliczonego tyknięcia w tej serii. Rejestrator
zużył 0,88–2,96 s CPU na pięć uruchomień danej konfiguracji, oddzielnie
od badanego procesu. Nie doliczano pamięci GPU, serwera obrazu ani usług.

## Warunki i ograniczenia

- EndeavourOS, Linux 7.3.8-3-salkim-zen3, Ryzen 7 5700X, 32 GiB RAM,
  profil performance, RX 7800 XT, Mesa 26.3.2, BlueZ 5.88 bez użycia BLE.
  Baza 41294c4 z lokalnymi zmianami Etapu 02, Rust 1.100.1, Slint 1.19.1,
  Winit, Fluent, accessibility, ten sam widok i Cargo.lock, release bez pakowania.
- Każda kombinacja miała oddzielny ekran 2700 × 1800. Dwanaście serii
  działało równolegle na jednym komputerze. Każdy proces miał widoczne
  okno 1200 × 800 jednostek logicznych, statyczny wzorzec, zero urządzeń.
  KWin 6.8.4 działał z wirtualnym wyjściem Wayland. FemtoVG korzystał
  z urządzenia renderD128. Xvfb 21.1.26 był samodzielnym serwerem X11
  z llvmpipe. Wyniku Xvfb nie należy przenosić na sprzętowe OpenGL w Xorg.
  Równoległość i współdzielenie pamięci mogą wpływać na rezydentność.
- Użyto SLINT_SCALE_FACTOR. Zweryfikowane rozmiary to 1200 × 800,
  1500 × 1000, 1800 × 1200 i 2400 × 1600. Skala 125% miała osobną krótką
  próbę na pulpicie KDE Wayland i XWayland. Oba fizyczne ekrany 2560 × 1440
  mają skalę 100%. Przenoszenie okna między ekranami o różnych DPI pozostaje
  niesprawdzone. Nie zmieniano ustawień wyświetlania użytkownika.
- W X11 sprawdzono zmianę rozmiaru do 680 × 480, motywy systemowy, jasny
  i ciemny, polskie znaki, fokus, Tab, Shift+Tab, strzałki, Enter, Escape
  w menu i zamknięcie okna klawiaturą dla obu wariantów.
- Przerwaną serię wstępną wyłączono przed rozpoczęciem pełnego pomiaru.
  W serii właściwej zapisano 60 kompletnych uruchomień po 300 próbek.
  Nie mierzono zimnego startu, czasu prezentacji, zminimalizowanego okna
  ani scenariuszy pracy z urządzeniami. Znacznik rozmiaru po 500 ms służy
  wyłącznie do sprawdzenia geometrii.

## Blokada Windows

Brak aktywnego natywnego pulpitu Windows. Zgodnie z decyzją użytkownika
nie uruchamiano maszyny wirtualnej. Obie wersje x86_64-pc-windows-msvc
zbudowano skrośnie przez cargo-xwin 0.24.1. Pomocnicza próba Wine pod Xvfb
potwierdziła geometrię w czterech skalach. W czystym prefiksie Wine
Software nie znalazł domyślnego fontu i zakończył pracę w Slint
systemfonts.rs. Wskazanie Noto Sans przez SLINT_DEFAULT_FONT w środowisku
testowym umożliwiło uruchomienie obu wariantów. Wyniki Wine nie wchodzą
do tabeli. Do pełnego odbioru potrzeba natywnego Windows ze sterownikiem
OpenGL, powtórzenia serii i sprawdzenia domyślnego fontu bez nadpisania.

## Odtworzenie

Zbuduj [oba programy](building.md). W wybranej sesji ustaw właściwy
DISPLAY lub WAYLAND_DISPLAY i usuń drugi z otoczenia procesu. Dla każdej
skali 1, 1.5 i 2 uruchom poniższe polecenie z odrębnym plikiem CSV.
Skrypt nie nadpisuje istniejących danych. Na Windows dodaj rozszerzenie
.exe do ścieżki programu i użyj Pythona 3. Uruchomienie wymaga widocznego
pulpitu mieszczącego okno. Poniższy przykład dotyczy Software na Waylandzie przy 100%.

```sh
python3 scripts/measure_gui.py target/software/release/lumalink wayland-software-1.csv --scale 1
python3 scripts/summarize_gui.py wayland-software-1.csv
```

[Rejestrator](../scripts/measure_gui.py) czeka 60 s po potwierdzeniu rozmiaru
i próbkuje co sekundę przez 300 s. Na Linuksie czyta smaps_rollup, VmHWM
oraz utime i stime. Na Windows korzysta z GetProcessMemoryInfo i GetProcessTimes.
[Podsumowanie](../scripts/summarize_gui.py) wymaga pięciu kompletnych serii.
P95 to 285. wartość po posortowaniu 300 próbek rosnąco. MiB oznacza 1 048 576
bajtów. Na Windows miarą podstawową jest Working Set, a PrivateUsage
pozostaje odrębnym polem.
