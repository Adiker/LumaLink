# Metoda pomiarów Etapu 16

20 grudnia 2026, EndeavourOS x86_64, Linux 7.3.8-3-salkim-zen3, Ryzen 7 5700X,
32 GiB RAM, Mesa 26.3.2, BlueZ 5.88, CSR8510 A10, MELK-OA21 A1 z nieznanym
firmware. LumaLink na bazie `5cccacc` ze zmianami Etapu 16, Cargo.lock, Rust
1.100.1, Slint 1.19.1, Software, lokalny plik wykonywalny release bez paczki.
Pomiar obejmuje proces aplikacji. Koszty GPU, kompozytora, Xvfb, BlueZ i usług
sesji pozostają poza RSS i CPU aplikacji. Nie było procesów pomocniczych paczki.

## Odtwarzanie

Przykład pojedynczego pomiaru na wydzielonym ekranie X11 z limitem dla całej grupy.
Wymaga Pythona 3, Xvfb, xauth, systemd z cgroups v2 i środowiska budowania projektu.
Osobny plik dla każdej próby. Przed kolejnym uruchomieniem zmień nazwę pliku.

```sh
cargo build --locked --release --features budget
mkdir -p target/measure/raw
systemd-run --user --scope -p MemoryMax=1500M -p MemorySwapMax=0 \
  env -u WAYLAND_DISPLAY xvfb-run -a -s '-screen 0 2500x1700x24 -noreset' \
  python -B scripts/budget.py target/release/lumalink \
  target/measure/raw/new-bench-x11-1-U4-1.json U 4 --scale 1
python -B scripts/test_budget.py
```

Użyj osobnego wirtualnego KWin bez XWayland dla `wl`, usuń DISPLAY i ustaw
WAYLAND_DISPLAY na jego gniazdo. W badaniu użyto KWin 6.8.4 z opcjami
`--virtual --no-lockscreen --width 7500 --height 3500` w prywatnej sesji
D-Bus, z rozmieszczaniem Smart. Klienci używali magistrali sesji użytkownika.
Xvfb 26.1.0 miał pięć ekranów po 2500 × 1700. Każde okno miało 1200 × 800
jednostek logicznych, ze skalą Slint 1, 1.5 lub 2. Kontrolowano rozmiar klienta.
W serii pięć procesów startowało co ok. 370 ms z osobnymi katalogami.
Niektóre serie działały równolegle. PSS zależy od współdzielenia stron.
Okna na wirtualnych pulpitach nie dowodzą fizycznej prezentacji na monitorze.
Przy `--minimized` potrzebny jest menedżer okien. W Xvfb pomocniczy klient
X11 obsługiwał WM_CHANGE_STATE, ustawiał WM_STATE i _NET_WM_STATE_HIDDEN,
odmapowywał okno i sprawdzał IsUnmapped. Wayland pozwala tu potwierdzić
żądanie i stan Slint, bez niezależnej kontroli minimalizacji przez kompozytor.

Parametry programu pomiarowego podaje `python scripts/budget.py --help`.
Tryb standardowy używa symulacji transportu i odcina systemową magistralę D-Bus.
Wyłącznie opcja `--oa21` z prywatnym plikiem konfiguracji pojedynczego
urządzenia pozwala skryptowi użyć BlueZ. Wymaga zgodności powiązania i nazwy.
**U 1 z tą opcją zmienia światło.** Zapewnij możliwość ręcznego wyłączenia
w razie utraty łączności. Samo I 1 nie zapisuje do GATT. Wykorzystano 32 s
opóźnienia przed skanem w rozgrzewce, a w ostatnich dwóch I1 jedną sekundę.
Przy problemach z łącznością w części prób zmieniono początkowy limit nadzoru
LE z 420 na 2000 ms. Wśród zaliczonych serii dotyczy to retryD. Przywrócono
420 ms. Limit początkowy może się różnić od później wynegocjowanej wartości.

## Obciążenie i liczniki

- Po 60 s od startu osobny proces zapisuje punkt bazowy i 300 przyrostów
  co sekundę. D ma 1800 przyrostów. Każdy wiersz próbek zawiera kolejno czas
  monotoniczny od początku obserwacji w sekundach, skumulowane sekundy CPU,
  RSS, PSS i VmHWM w MiB, liczbę deskryptorów, wątków oraz sumę dobrowolnych
  przełączeń kontekstu żywych wątków. RSS i PSS pochodzą z smaps_rollup.
  Pomiar 1 Hz może przeoczyć krótki skok. Szczyt procesu pochodzi z /proc/PID/status.
- Średnie CPU to 100 × przyrost (utime + stime) w sekundach / faktyczny czas.
  Jeden rdzeń odpowiada 100%. Zerowy przyrost oznacza wynik poniżej rozdzielczości
  licznika. `observer_s` mierzy czas CPU sterownika Python łącznie z obsługą
  wejść. `wakes` to wybudzenia wątku Tokio od stanu przed do stanu po próbie.
  `max_queue` jest maksimum obserwowanym przez koordynator.
- I0 i I1 mierzą bezczynność po skanie. U generuje pięć cykli po minucie.
  Na cykl przypada 200 zmian RGB, 200 jasności (po 10 s przy 20 Hz),
  10 wyborów efektu, dwie sceny po 3 polecenia i powrót na ekran główny
  z 20 s spoczynku. Wejścia wywołują funkcje zwrotne Slint. Przechodzą przez
  koordynator, kolejki sesji i koder. Symulowany Link natychmiast kończy zapis.
  I i U dla 2, 4, 8 celów to M2, M4, M8. U1 na sprzęcie dodatkowo włącza
  światło przed próbkowaniem i wysyła wyłączenie po zakończeniu, jeśli sesja działa.
- E obejmuje pusty skan, błąd niedostępnego adaptera w symulatorze,
  niedostępną magistralę sesji wraz z portalem XDG, zerwanie drugiego zapisu
  sceny i zawieszone łączenie do timeoutu. To szersza awaria niż brak samego
  portalu. Nie wyłączano systemowego adaptera. D co 30 s łączy jeden cel,
  odtwarza dwie sceny i rozłącza. Kontrole przypadają na 8., 13. i 25. sekundę.
- P95 to element na pozycji ceil(0,95 × N) od 1 po sortowaniu. Analiza dotyczy
  każdej próby z osobna. W CSV `over` liczy próbki RSS na progu lub ponad nim,
  `aux_p95` to pomocniczy P95 PSS, `cpu_over` liczy jednosekundowe przedziały
  od 0,5%. Próg CPU dotyczy średniej za cały pomiar I. Wiersze E i D mają
  pomocnicze porównanie do 60 MiB. Kompletność i osiągnięcie celu są oceniane osobno.

## Start i odtworzenie raportu

Wymagany jest python-xlib. Uruchom na pustym Xvfb 1400 × 900 z opcją
`-noreset` i bez WAYLAND_DISPLAY. Pierwsze uruchomienie kalibruje wzorce.
Skrypt porównuje skróty pełnych obrazów okna, przed i po kliknięciu
„Zapisane” przez XTest. Zegar monotoniczny zgłasza 1 ns rozdzielczości,
odpytywanie ma przerwę 2 ms plus koszt odczytu i haszowania. Markery
wewnętrzne są w mikrosekundach od początku inicjalizacji backendu do jego
wyboru, powrotu z show i obsługi timera przez pętlę. Gotowość BLE nie
blokuje interfejsu. Aplikacja rozpoczyna skan dopiero na żądanie.
Brak systemowego D-Bus symuluje brak dostępu do Bluetooth.

```sh
cargo build --release --locked
env -u WAYLAND_DISPLAY xvfb-run -a -s '-screen 0 1400x900x24 -noreset' \
  python -B scripts/budget_start.py target/release/lumalink target/measure/warm.json
cargo build --release --locked --features budget
env -u WAYLAND_DISPLAY xvfb-run -a -s '-screen 0 1400x900x24 -noreset' \
  python -B scripts/budget_start.py target/release/lumalink target/measure/markers.json --markers
python -B scripts/budget_archive.py target/measure target/summary
python -B scripts/budget_stats.py docs/budgets/samples.json.gz target/summary/runs.csv
python -B scripts/budget_summary.py target/summary
```

Ostatnie dwa polecenia przeliczają dołączone dane. Porównaj oba CSV z wersjami
w tym katalogu. Nazwa próby to `new-WARIANT-SERWER-SKALA-ZADANIE-NUMER`.
Zadanie łączy nazwę i liczbę celów, np. I0, U8, timeout1. Warianty min i min2
oznaczają osobne próby po minimalizacji, size zmienia tylko
`CARGO_PROFILE_RELEASE_OPT_LEVEL=s`. Próby sprzętowe mają nazwy retry z opcjonalną
literą, rodzajem I lub U i numerem. Pierwotne próby bez prefiksu new lub retry
są w danych jednostkowych, poza zestawieniem pięciu nowych procesów.
