<p align="center">
  <img src="packaging/lumalink.svg" width="88" alt="">
</p>
<h1 align="center">LumaLink</h1>
<p align="center">
  <a href="README.md">English</a> · <strong>Polski</strong>
</p>
<p align="center">
  <a href="https://github.com/Adiker/LumaLink/releases/latest">Pobierz</a> ·
  <a href="#instalacja">Instalacja</a> ·
  <a href="#pierwsze-połączenie">Pierwsze połączenie</a> ·
  <a href="docs/quickstart.md#gdy-urządzenie-nie-odpowiada">Rozwiązywanie problemów</a> ·
  <a href="docs/README.md">Dokumentacja</a>
</p>

Steruj taśmami LED przez Bluetooth Low Energy (BLE) w systemach **Linux i Windows**.
Ustaw kolor jednej taśmy, zmień jasność kilku lamp jednocześnie lub zapisz
scenę z osobnymi ustawieniami dla każdego urządzenia.

**Polski i angielski** · Język zmienisz na górnym pasku obok motywu.
Zmiana działa od razu, a aplikacja zapamiętuje wybór na komputerze.
Przełącznik języka i motyw OLED są dostępne od wersji 0.2.0.

![LumaLink po polsku z paletą kolorów RGB i regulacją jasności](docs/images/lumalink-pl.png)

## Możliwości

- **Wygląd** — wybierz motyw systemowy, jasny, ciemny lub [OLED z czarnym tłem](docs/images/lumalink-oled-pl.png).
- **Kolor i jasność** — wybierz kolor z palety lub wpisz kod, np. `#FF7020`. Jasność ustawisz osobno. Zgodne kontrolery pozwalają też ustawić biel i temperaturę barwową.
- **Wysyłaj na żywo** — kółko myszy zmienia wartość suwaka lub wybór na liście. W trybie na żywo wybór efektu, sceny sprzętowej, czułości lub EQ trafia do kontrolera bez dodatkowego kliknięcia.
- **Efekty** — wyszukaj efekt po nazwie lub numerze, ustaw szybkość albo włącz reakcję światła na dźwięk z mikrofonu kontrolera.
- **Grupy** — zaznacz kilka taśm i wyślij do nich to samo polecenie. Panel pokaże funkcje wspólne dla całego wyboru.
- **Sceny lokalne** — jednym kliknięciem przyciemnij lampę na biurku, wyłącz oświetlenie półki i uruchom efekt za monitorem. LumaLink zapisuje urządzenia, grupy i sceny na komputerze oraz obsługuje eksport i import kopii JSON.
- **Automatyzacja i zasobnik** — skonfiguruj harmonogramy offline (godzinowe i słoneczne NOAA z obsługą zmiany czasu DST), reakcje na blokadę, odblokowanie i uśpienie systemu (w tym sceny lokalne), wyłącznik czasowy, zasobnik systemowy (`--tray` z pojedynczą instancją) oraz lekkie CLI (`lumalink ctl`).

## Zgodne kontrolery

Obsługa protokołów BLE jest eksperymentalna. LumaLink sprawdza nazwę
Bluetooth, a po połączeniu weryfikuje zgodną zapisywalną charakterystykę GATT.

| Rodzina | Protokół (GATT) | Początek nazwy Bluetooth | Efekty | Sceny sprzętowe |
|---|---|---|---:|---:|
| MELK | FFF0 / FFF3 | `MELK-` | 213 | 28 |
| Lotus | FFF0 / FFF3 | `ELK-`, `ELK~`, `ELK_`, `XSL-`, `CLK-` | 29 | — |
| Triones / HappyLighting | FFD5 / FFD9 | `Triones-`, `Triones+`, `QHM-`, `LEDBlue-` | 20 | — |
| Magic Home / Zengge BLE | FFE5 / FFE9 | `LEDnet` (poza `LEDnetWF`) | 20 | — |
| Zengge LEDnetWF | FFFF / FF01 | `LEDnetWF` | 20–23 | — |
| Govee BLE | `...1910` / `...2b11` | `Govee_H`, `ihoment_H`, `GBK_H` | — | — |

**LEDnetWF jest eksperymentalny.** Użytkownik potwierdził działanie nowych regulatorów efektów na Mini RGB (`0x33`). Pozostałe modele wymagają prób sprzętowych.
Zapis GATT nie potwierdza zmiany światła. Sprawdź [ograniczenia i plan testu](docs/lednetwf.md).

Tabela opisuje katalogi dostępne w aplikacji. [Testy sprzętowe](docs/f6.md)
objęły jeden **MELK-OA21 A1 na Linuksie**. Do sprawdzenia na sprzęcie
pozostają kontrolery Lotus, Triones, Magic Home, połączenia BLE na Windows
i grupy kilku urządzeń.

## Instalacja

Potrzebujesz komputera **x86-64** z adapterem BLE. Na Linuksie wymagana jest
usługa BlueZ, a na Windows biblioteki uruchomieniowe Visual C++ x64.
Z [najnowszego wydania](https://github.com/Adiker/LumaLink/releases/latest)
pobierz plik dla swojego systemu. W miejsce `WERSJA` wpisz numer z nazwy pliku.

| System | Instalacja |
|---|---|
| Arch Linux / EndeavourOS | Gotowy pakiet z AUR zainstalujesz przez `yay -S lumalink-bin`. Pobrany plik z wydania zainstalujesz przez `sudo pacman -U ./lumalink-WERSJA-1-x86_64.pkg.tar.zst`. |
| Ubuntu 24.04 | W katalogu z pobranym plikiem uruchom `sudo apt install ./lumalink_WERSJA_amd64.deb`. |
| Linux AppImage | Nadaj prawo wykonania przez `chmod +x LumaLink-WERSJA-x86_64.AppImage`, potem uruchom `./LumaLink-WERSJA-x86_64.AppImage`. |
| Windows x64 | Uruchom `LumaLink-WERSJA-x64.exe`, a potem otwórz LumaLink z menu Start. Instalator jest niepodpisany. |

Na Arch wybierz **jeden** [wariant AUR](docs/packaging.md#trzy-warianty-aur).
Aby skompilować program, użyj `yay -S lumalink` dla stabilnego wydania
lub `yay -S lumalink-git` dla gałęzi `main`.

## Pierwsze połączenie

1. Włącz zasilanie kontrolera i Bluetooth. Rozłącz aplikację na telefonie.
2. Kliknij **Szukaj**. Odczekaj 10 sekund, sprawdź identyfikator urządzenia i kliknij **Połącz**.
3. Po nawiązaniu połączenia kliknij **Włącz**, wybierz kolor i kliknij **Wyślij kolor**. Jasność ustaw osobno przyciskiem **Wyślij jasność**.

Komunikat **Wysłano** oznacza, że zapis Bluetooth się zakończył. Sprawdź
na taśmie, czy światło się zmieniło. [Instrukcja użytkownika](docs/quickstart.md)
opisuje zapisywanie urządzeń, grupy, sceny i problemy z połączeniem.

## Budowanie ze źródeł

Po instalacji Rustup i [zależności systemowych](docs/building.md) uruchom
poniższe polecenia w katalogu głównym repozytorium.

```sh
cargo run --release --locked
cargo test --locked
```

Domyślnie aplikacja renderuje interfejs programowo. Wariant FemtoVG z OpenGL
uruchomisz przez `cargo run --release --locked --no-default-features --features femtovg`.
Do polecenia uruchomienia dodaj `-- --version`, aby wyświetlić wersję,
`-- --tray`, aby uruchomić w zasobniku, `-- --probe`, aby sprawdzić interfejs bez Bluetooth,
lub użyj `lumalink ctl --help` do bezokienkowego sterowania z wiersza poleceń.

## Więcej informacji

- [Dokumentacja według tematów](docs/README.md) — obsługa aplikacji, protokół BLE, architektura i raporty z testów.
- [Historia zmian](CHANGELOG.md) · [Zgłoś problem](https://github.com/Adiker/LumaLink/issues)
- [GPL-3.0-only](COPYING) · [Noty autorów zależności](THIRD_PARTY_NOTICES.md)
