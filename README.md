# LumaLink

LumaLink to projekt desktopowego kontrolera oświetlenia Bluetooth Low Energy
dla Linuksa i Windows. Interfejs Slint umożliwia wyszukiwanie i równoległe
sterowanie kontrolerami fff0. Panel pokazuje funkcje wspólne dla wybranych urządzeń.

[Pobierz wydanie](https://github.com/Adiker/LumaLink/releases/latest) ·
[Instalacja i warianty AUR](docs/packaging.md) · [Pierwsze kroki](docs/quickstart.md)

Na Arch Linux wybierz jeden pakiet: `lumalink` (stabilne źródła),
`lumalink-bin` (gotowy program) lub `lumalink-git` (bieżący main).

Etap 03 dodaje do biblioteki
[model domenowy](docs/model.md). Etap 04 udostępnia [wzorce fff0](docs/fff0-vectors.md)
do testów. Etap 05 dodaje [identyfikację fff0 i kontrolę GATT](docs/fff0-identification.md).
Etap 06 udostępnia [kodery ramek i katalogi efektów](docs/fff0-encoding.md).
Etap 07 dodaje [testowy symulator transportu BLE](docs/transport.md).
Etap 08 łączy [sesje i kolejki poleceń](docs/sessions.md) z symulatorem.
Etap 09 dodaje [adapter BlueZ i WinRT oraz diagnostykę BLE](docs/ble.md).
Etap 10 łączy [panel Slint z sesją Tokio](docs/control.md).
Etap 11 dodaje [ustawienia, zapis urządzeń i ponowne powiązanie](docs/configuration.md).
Etap 12 udostępnia [panel fff0, diagnostykę i licencje offline](docs/panel.md).
Etap 13 dodaje [grupy i wielokrotny wybór urządzeń](docs/groups.md).
Etap 14 udostępnia [sceny lokalne i selektywne ponawianie](docs/scenes.md).
Etap 15 zawiera [wyniki F6 na Linuksie i procedurę próby na Windows](docs/f6.md).
Etap 16 dokumentuje [budżety pamięci, CPU i czasu startu](docs/budgets.md).
Etap 17 dodaje [pakiety AUR, AppImage, DEB i NSIS oraz archiwum źródeł](docs/packaging.md).

```sh
cargo run --release --locked
cargo run --release --locked --no-default-features --features femtovg
```

Pierwsze polecenie uruchamia wariant Software, drugie FemtoVG z OpenGL.
Opcja `--version` wypisuje wersję bez otwierania okna. Opcja `--probe`
uruchamia wzorzec graficzny z Etapu 02 bez uruchamiania Bluetooth.

[Porównanie rendererów](docs/renderers.md) · [Budowanie i testy](docs/building.md) ·
[Audyt zależności](docs/licensing.md) · [Noty autorów](THIRD_PARTY_NOTICES.md) ·
[GPL-3.0-only](COPYING)

## Dokumentacja wydania

[Instrukcja użytkownika i rozwiązywanie problemów](docs/quickstart.md) ·
[Odbiór próbnego wydania i procedura dla dewelopera](docs/release.md)
