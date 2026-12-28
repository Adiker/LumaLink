# LumaLink 0.6.0

- Dodano eksperymentalną obsługę kontrolerów i taśm **Govee BLE** ([dokumentacja](docs/govee.md), `Govee_H*`, `ihoment_H*`, `GBK_H*`, usługa `...1910` / zapis `...2b11` / opcjonalne powiadomienia `...2b10`) z rozróżnieniem wariantów `govee_rgb` (`33 05 02`, jasność 0–255) i `govee_rgbic` (`33 05 15 01 ... FF 7F`, jasność 0–100), 20-bajtowym kodowaniem z sumą XOR bez alokacji sterty oraz pasywnym i na-żądanie odczytem stanu `0xAA`.
- Przebudowano narzędzie diagnostyczne [`ble_probe`](docs/ble.md) na pełny rejestr wieloprotokołowy (wszystkie 5 rodzin: `fff0`, `triones`, `magichome`, `lednetwf`, `govee`) oraz dodano tryb `--dump <NAZWA> [--json]` generujący zanonimizowany zrzut usług i charakterystyk GATT bez żadnych zapisów i bez adresów MAC.
- Dodano polecenie CLI `lumalink ctl query` (odczyt stanu GATT na żądanie przez lokalne IPC) oraz dokładną etykietę aktywnego sterownika i wariantu w **Diagnostyce** i zanonimizowanym raporcie diagnostycznym (także dla profili bez katalogu efektów).

**English**

- Added experimental support for **Govee BLE** strips and bulbs ([docs](docs/govee.md), `Govee_H*`, `ihoment_H*`, `GBK_H*`, service `...1910` / write `...2b11` / optional notify `...2b10`) covering both `govee_rgb` (`33 05 02`, 0–255 brightness) and `govee_rgbic` (`33 05 15 01 ... FF 7F`, 0–100 brightness), zero-allocation 20-byte XOR framing, and passive/on-demand `0xAA` state readback.
- Upgraded the [`ble_probe`](docs/ble.md) diagnostic example to the full multi-protocol registry (`fff0`, `triones`, `magichome`, `lednetwf`, `govee`) and added `--dump <NAME> [--json]` to produce anonymized, read-only GATT service/characteristic dumps for hardware reports without MAC addresses or writes.
- Added the `lumalink ctl query` CLI subcommand (on-demand GATT state query over local IPC) and explicit driver/variant labels in **Diagnostics** and exported diagnostic reports (including profiles without an effect catalogue).

# LumaLink 0.5.0

- Dodano obsługę pojedynczej instancji (single-instance) przy uruchamianiu GUI: ponowne uruchomienie `lumalink` przywołuje istniejące okno przez lokalne IPC zamiast otwierać duplikat (również z trybu `--tray`).
- Dodano dedykowaną zakładkę **Automatyzacja** (oddzieloną od **Diagnostyki**) z ustawieniami zasobnika i autostartu, zdarzeniami pulpitu (`on_lock`, `on_unlock`, `on_suspend`) obsługującymi sceny lokalne, konfiguracją lokalizacji NOAA offline oraz pełnym edytorem harmonogramów.
- Przebudowano [planistę harmonogramów](docs/configuration.md#harmonogram-i-zmiana-czasu) na pełną obsługę zmiany czasu (DST) przez reguły strefy czasowej systemu operacyjnego (Linux i Windows, bez nowych zależności) oraz natychmiastowe przeliczanie po wybudzeniu komputera (`Resume`).
- Dodano pasywny odczyt powiadomień GATT oraz opcjonalne zapytanie o stan na żądanie (**Odczytaj stan** / **Wczytaj do edytora**) dla `LEDnetWF` (`FF02`) i `Triones`/`MagicHome` (`FFD4`/`FFE4`), z wykorzystaniem raportowanego zasilania w `lumalink ctl toggle` i `lumalink ctl status --json` (przy pełnym zachowaniu zera spekulatywnych zapisów po połączeniu).
- Włączono regulację szybkości efektów (0–100%) w panelu i CLI dla kontrolerów `Triones` i `MagicHome` oraz podzielono definicje interfejsu Slint na moduły wielokrotnego użytku.

**English**

- Added single-instance GUI activation: launching `lumalink` while an instance is already running brings the existing window to the foreground over local IPC instead of opening a duplicate (including when hidden via `--tray`).
- Added a dedicated **Automation** view (separated from **Diagnostics**) for system tray and autostart settings, desktop hooks (`on_lock`, `on_unlock`, `on_suspend`) supporting local scenes, offline NOAA location settings, and a full schedule rule editor.
- Rebuilt the [offline scheduler](docs/configuration.md#harmonogram-i-zmiana-czasu) for full daylight saving time (DST) accuracy using OS timezone rules on Linux and Windows (zero new dependencies) plus immediate rescheduling on system resume (`Resume`).
- Added passive GATT notification readback and on-demand read-only status queries (**Read state** / **Apply to editor**) for `LEDnetWF` (`FF02`) and `Triones`/`MagicHome` (`FFD4`/`FFE4`), feeding reported power state into `lumalink ctl toggle` and `lumalink ctl status --json` while preserving zero speculative writes on connect.
- Enabled effect speed control (0–100%) in the UI and CLI for `Triones` and `MagicHome` controllers, and modularized Slint UI components and pages.

# LumaLink 0.4.4

- [LEDnetWF SIMPLE](docs/lednetwf.md) obsługuje szybkość efektów 0–100% i, na wybranych modelach, jasność efektów 1–100%. Ustawienia działają w panelu, scenach lokalnych i CLI.
- Dodano trzy warianty efektu świecy, sterowanie mikrofonem i niezależną jasność na zgodnych urządzeniach. Poprawiono rozpoznawanie modeli i dobór ramek BLE.
- Przed zapisaniem sceny z jasnością efektu wyeksportuj konfigurację, jeśli planujesz wrócić do starszej wersji. Może ona odrzucić nowe pole.

**English**

- [LEDnetWF SIMPLE](docs/lednetwf.md) now supports effect speed from 0 to 100% and effect brightness from 1 to 100% on compatible models. Both settings work in the panel, local scenes and CLI.
- Added three candle presets, microphone controls and independent brightness on supported devices. Improved model detection and BLE command selection.
- If you plan to downgrade, export your settings before saving a scene with effect brightness. Older versions may reject the new field.

# LumaLink 0.4.3

- Harmonogram zachowuje reguły godzinowe przy braku lokalizacji i w dni polarne. [Zmiana czasu](docs/configuration.md#harmonogram-i-zmiana-czasu) wymaga osobnej obsługi.
- Kółko myszy obsługuje suwaki i listy. Tryb na żywo obejmuje efekty, sceny sprzętowe, czułość i EQ. Niezależne zmiany w ciągu 60 ms nie kasują się nawzajem.
- Ikona w zasobniku systemowym na Linuksie (`StatusNotifierItem`) udostępnia podpowiedź dymka `LumaLink` po najechaniu kursorem (zgodnie z Windows).
- Poprawiono sprawdzanie sum źródeł runtime AppImage.
- [LEDnetWF](docs/lednetwf.md) Mini RGB (`0x0033`) używa krótkich ramek zasilania i RGB z debug2. Pozostałe modele zachowują poprzedni format.

**English**

- Clock rules survive missing location data and polar days. Timers still assume a fixed UTC offset across daylight saving changes.
- Sliders and dropdowns support the mouse wheel. Live send covers effects, built-in scenes, sensitivity and EQ. Independent edits survive the 60 ms update window.
- The Linux system tray icon (`StatusNotifierItem`) exposes the `LumaLink` hover tooltip (matching Windows).
- Fixed AppImage runtime source verification.
- [LEDnetWF](docs/lednetwf.md) Mini RGB (`0x0033`) uses the compact power and RGB frames from debug2. Other models retain their previous format.

# LumaLink 0.4.2

- Dodano eksperymentalną obsługę kontrolerów BLE **Zengge `LEDnetWF`** (`FFFF` / `FF01`, opcjonalne powiadomienia `FF02`), w tym wariantu `LEDnetWF010033...` (`0x33` / `Ctrl_Mini_RGB`) oraz wariantów RGBW i RGBCW, z rozdzieleniem prefiksu `LEDnetWF` od starszego sterownika `MagicHome` (`FFE5` / `FFE9`), 8-bajtowym nagłówkiem transportowym BLE i katalogiem 20 wbudowanych efektów SIMPLE (`0x38` / `0x61`).
- Zaktualizowano panel, diagnostykę i walidację możliwości CLI (`lumalink ctl`) o rodzinę `LEDnetWF` oraz zweryfikowano brak regresji budżetów RAM i CPU (zerowe alokacje na ścieżce kodowania ramek, brak nowych zależności).

# LumaLink 0.4.1

- Naprawiono artefakty i przekłamania renderowania interfejsu w rendererze Software na Waylandzie przy skalowaniu innym niż 100% oraz przenoszeniu okna między monitorami o różnym DPI (obejście braku zerowania wieku bufora przy zmianie rozmiaru w `softbuffer 0.4.8` przez wymuszenie pełnego przerysowania obu naprzemiennych buforów).
- Poprawiono responsywne skalowanie interfejsu przy powiększaniu i maksymalizacji okna (usunięcie sztywnego limitu szerokości treści, płynne skalowanie pola wyboru koloru HSV, odstępów suwaków, panelu Diagnostyki, pola historii zdarzeń, przeglądarki licencji oraz podglądu `--probe`) przy zachowaniu zużycia RAM i CPU w budżecie.

# LumaLink 0.4.0

- Przebudowano warstwę protokołów na statyczny rejestr wieloprotokołowy (bez narzutu sterty dla nieużywanych sterowników) i dodano eksperymentalną obsługę kontrolerów **Triones / HappyLighting** (`FFD5/FFD9`) oraz **Magic Home / Zengge BLE** (`FFE5/FFE9`) wraz z katalogiem 20 wbudowanych efektów.
- Dodano bezokienkowy tryb wiersza poleceń **`lumalink ctl`** (`list`, `status`, `show`, `scene`, `power`, `toggle`, `rgb`, `brightness`, `white`, `ct`, `effect`, `sleep`, `--standalone`) uruchamiany przed inicjalizacją GUI (~15 MiB RSS), z walidacją możliwości profilu przed skanowaniem BLE oraz równoległym fan-outem w trybie standalone.
- Dodano **lokalny serwer IPC** (Unix domain socket `0600` na Linuksie, lokalny Named Pipe na Windows, zero nowych zależności), dzięki któremu `lumalink ctl` kieruje polecenia bezpośrednio do działającej instancji GUI/zasobnika bez konfliktu BLE `Busy`.
- Dodano **zasobnik systemowy v2** (natywny D-Bus `StatusNotifierItem` / `dbusmenu` na Linuksie z dynamicznym podmenu **Sceny**, statusem i odświeżaniem języka oraz Win32 `Shell_NotifyIconW` z własną ikoną LumaLink na Windows), opcję minimalizacji do zasobnika oraz flagę startową `--tray`.
- Dodano **automatyzację pulpitu i harmonogramy offline**: przełącznik autostartu w zasobniku, wyzwalacze blokady ekranu i uśpienia systemu (ScreenSaver / `logind` na Linuksie, WTS / PowerBroadcast na Windows), harmonogramy czasowe oraz kalkulator wschodu i zachodu słońca NOAA działający w 100% offline.
- Dodano **wyłącznik czasowy** (sleep timer) dla aktywnych sesji oraz **eksport i import kopii konfiguracji** w formacie JSON (z opcjonalnym czyszczeniem powiązań BLE i identyfikatora adaptera).
- Zaktualizowano komunikaty skanowania, diagnostyki i błędów GATT do modelu wieloprotokołowego oraz naprawiono synchronizację zasobnika i adaptera po imporcie konfiguracji i zmianie języka.

# LumaLink 0.3.0

- Zmniejszono zużycie pamięci RAM na ekranach 100%, 150% i 200% (profil wydania z LTO i `opt-level = "z"`, bezalokacyjny katalog efektów, leniwe ładowanie historii Diagnostyki oraz zwarty domyślny rozmiar okna `960×660` przy zachowaniu pełnej funkcjonalności i skalowania). Rozmiar pliku binarnego spadł o ponad 60%.
- Naprawiono powrót do sterowania po uśpieniu systemu (automatyczne czyszczenie własnego starego łącza po utracie sesji oraz jawny przycisk **Rozłącz w systemie i połącz** przy błędzie „Urządzenie zajęte”). Potwierdzono sprzętowo na MELK-OA21 A1 na Linuksie.
- Dodano wyświetlanie siły sygnału RSSI (dBm) na liście skanowania oraz wybór adaptera Bluetooth w zakładce Diagnostyka.
- Dodano opcjonalny tryb **Wysyłaj na żywo** (domyślnie wyłączony, throttling 60 ms), strumieniowe wyniki skanowania, szybkie łączenie z zapisanym urządzeniem (`early-exit`), usuwanie zapisanych urządzeń (z potwierdzeniem i czyszczeniem grup/scen), trwałe ostatnie kolory oraz przycisk **Użyj koloru z panelu** i listę efektów w edytorze scen.
- Dodano raportowanie zweryfikowanego trybu zapisu GATT (`WithoutResponse` / `WithResponse`) oraz przycisk **Kopiuj raport diagnostyczny** (zanonimizowany eksport bez nazw i adresów BLE).

# LumaLink 0.2.0

- Dodano motyw OLED z czarnym tłem. Wyrównano napisy na paskach i przy suwakach, poprawiono widoczność komunikatów i układ małych okien.
- Poprawiono sprawdzanie kodów HEX podczas edycji oraz anulowanie potwierdzeń klawiszem Escape.
- Dodano wybór języka polskiego i angielskiego obok motywu. Język można
  zmienić podczas połączenia. Wybór zapisuje się w konfiguracji v5.
  Przy aktualizacji z v4 program tworzy kopię `config.v4.bak`.
- Dodano [angielską](README.md) i [polską](README.pl.md) wersję README,
  instrukcje w obu językach oraz [spis dokumentacji](docs/README.md).

# LumaLink 0.1.1

- W KDE Plasma okna używają identyfikatora Wayland i klasy X11 zgodnych
  z lumalink.desktop, aby przełącznik Alt+Tab mógł pokazać ikonę LumaLink.
- W AUR obok stabilnego pakietu ze źródeł dostępne są lumalink-bin
  z gotowym programem oraz lumalink-git z gałęzi main.
  Wszystkie warianty używają dotychczasowej konfiguracji.

# LumaLink 0.1.0

Pierwsza wersja testowa dla Linux x86-64 i Windows x64 obsługuje
kontrolery BLE profilu fff0. Umożliwia sterowanie zasilaniem, kolorem,
jasnością, efektami i trybami mikrofonu kontrolera. Ustawienia,
zapamiętane urządzenia, grupy i sceny są przechowywane lokalnie.

[Instrukcje pakietów](docs/packaging.md) opisują instalację i usuwanie
bez kasowania konfiguracji. Pakiety używają renderera Software.
Instalator Windows nie jest podpisany. Zakres weryfikacji sprzętu
podają [raporty F6](docs/f6.md). [Wyniki pomiarów](docs/budgets.md)
rozróżniają próby wykonane i niezmierzone.
