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
