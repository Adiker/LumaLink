# LumaLink

LumaLink to projekt desktopowego kontrolera oświetlenia Bluetooth Low Energy
dla Linuksa i Windows. Etap 02 udostępnia okno próbne Slint z motywami
Fluent, wzorcem graficznym i odczytem skali. Program nie korzysta jeszcze
z Bluetooth.

```sh
cargo run --release --locked
cargo run --release --locked --no-default-features --features femtovg
```

Pierwsze polecenie uruchamia wariant Software, drugie FemtoVG z OpenGL.
Opcja `--version` wypisuje wersję bez otwierania okna.

[Porównanie rendererów](docs/renderers.md) · [Budowanie i testy](docs/building.md) ·
[Audyt zależności](docs/licensing.md) · [Noty autorów](THIRD_PARTY_NOTICES.md) ·
[GPL-3.0-only](COPYING)
