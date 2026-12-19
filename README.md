# LumaLink

LumaLink to projekt desktopowego kontrolera oświetlenia Bluetooth Low Energy
dla Linuksa i Windows. Aplikacja wyświetla okno próbne Slint w stylu Fluent
ze wzorcem graficznym i odczytem skali. Etap 03 dodaje do biblioteki
[model domenowy](docs/model.md). Etap 04 udostępnia [wzorce fff0](docs/fff0-vectors.md)
do testów. Etap 05 dodaje [identyfikację fff0 i kontrolę GATT](docs/fff0-identification.md).
Etap 06 udostępnia [kodery ramek i katalogi efektów](docs/fff0-encoding.md).
Etap 07 dodaje [testowy symulator transportu BLE](docs/transport.md).
Etap 08 łączy [sesje i kolejki poleceń](docs/sessions.md) z symulatorem.
Etap 09 dodaje [adapter BlueZ i WinRT oraz diagnostykę BLE](docs/ble.md).
Okno próbne Slint nadal nie uruchamia Bluetooth.

```sh
cargo run --release --locked
cargo run --release --locked --no-default-features --features femtovg
```

Pierwsze polecenie uruchamia wariant Software, drugie FemtoVG z OpenGL.
Opcja `--version` wypisuje wersję bez otwierania okna.

[Porównanie rendererów](docs/renderers.md) · [Budowanie i testy](docs/building.md) ·
[Audyt zależności](docs/licensing.md) · [Noty autorów](THIRD_PARTY_NOTICES.md) ·
[GPL-3.0-only](COPYING)
