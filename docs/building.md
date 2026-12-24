# Budowanie LumaLink

[Dokumentacja](README.md) · [Przygotowanie pakietów](packaging.md#przygotowanie-pakietów)

Projekt składa się z jednego pakietu Rust 2024 z biblioteką i plikiem
wykonywalnym. Rustup odczytuje wersję 1.100.1, rustfmt i Clippy
z pliku [rust-toolchain.toml](../rust-toolchain.toml). Uruchamiaj polecenia
z katalogu głównego repozytorium. Do porównania licencji potrzebny jest
Python 3.9 lub nowszy bez dodatkowych modułów.

- **Linux x86_64 GNU** wymaga kompilatora i linkera C, pkg-config oraz
  plików deweloperskich D-Bus i Fontconfig. Na Ubuntu 24.04 zainstaluj
  `build-essential pkg-config libdbus-1-dev libfontconfig1-dev`.
  Na Arch Linux odpowiadają im `base-devel dbus fontconfig`.
- **Windows x86_64 MSVC** wymaga narzędzi Visual Studio Build Tools
  z komponentami C++ dla komputerów stacjonarnych i Windows SDK.
  Użyj rustup dla hosta `x86_64-pc-windows-msvc`.

## Tłumaczenia

Teksty w [interfejsie Slint](../ui/main.slint) zapisuj po angielsku w `@tr(...)`.
Polski odpowiednik dodaj do [katalogu PO](../ui/lang/pl/LC_MESSAGES/lumalink.po)
w kontekście `MainWindow`. Slint dołącza tłumaczenia podczas kompilacji.
Komunikaty z Rust korzystają z [modułu i18n](../src/i18n.rs).
Funkcja `text` i makro `tr_format!` przyjmują najpierw tekst polski, potem angielski.
Zachowaj te same argumenty formatowania w obu wersjach.

Test interfejsu z symulowanym BLE sprawdza zmianę języka podczas połączenia
i ponowne wczytanie ustawień. Na Linuksie uruchom go przez
`xvfb-run -a cargo test --locked --bin lumalink -- --ignored`.

## Weryfikacja

```sh
rustup show active-toolchain
cargo fmt --all -- --check
python3 scripts/check_licenses.py
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
```

Na Windows można użyć `py -3` zamiast `python3`. Wynikiem jest
`target/release/lumalink` lub `target/release/lumalink.exe`.
Test uruchamia program z opcją `--version` i porównuje wynik z manifestem.
Nie wymaga sesji graficznej, adaptera ani usługi BlueZ.

Po pobraniu zależności przez `cargo fetch --locked` i zainstalowaniu
toolchainu można powtórzyć budowę offline przez `cargo build --release --frozen`.
Zmiany zależności wymagają przeglądu Cargo.lock i [porównania licencji](licensing.md).

[CI](../.github/workflows/ci.yml) wykonuje kontrole osobno na Ubuntu 24.04
i Windows Server 2025 dla obu rendererów przy push i pull request. Artefakt każdego zadania
zawiera wersje narzędzi, graf funkcji, duplikaty oraz raport licencji.

## Renderery Software i FemtoVG

Domyślna funkcja `software` włącza renderer programowy. FemtoVG wymaga
OpenGL oraz wyłączenia domyślnej funkcji. Obie kompilacje zapisują program
pod tą samą nazwą. Aby zachować je równocześnie, użyj różnych katalogów.

```sh
cargo build --locked --release --target-dir target/software --no-default-features --features software
cargo build --locked --release --target-dir target/femtovg --no-default-features --features femtovg
cargo clippy --locked --all-targets --no-default-features --features femtovg -- -D warnings
cargo test --locked --no-default-features --features femtovg
python3 scripts/check_licenses.py --renderer femtovg
```

[Procedura pomiarów i wyniki](renderers.md) dotyczą wyłącznie statycznego
okna. Warianty są rozłączne. Nie używaj `--all-features`.

## Wyniki Etapu 01 z 18 grudnia 2026

Na Linuksie przeszły formatowanie, Clippy, test uruchomienia i budowa
release z blokadą. Wariant MSVC zbudowano skrośnie przy użyciu cargo-xwin
0.24.1 i polecenia
`cargo xwin build --release --locked --target x86_64-pc-windows-msvc`.
Oba programy wypisały `LumaLink 0.1.0`, przy czym plik EXE uruchomiono
pod Wine. [Porównanie grafów](licensing.md) obejmuje też Windowsowe Cargo
uruchomione pod Wine. Workflow sprawdzono lokalnie narzędziem actionlint.
Wyniki natywnych kompilacji i raporty licencji dla poszczególnych commitów
są dostępne w [historii CI](https://github.com/Adiker/LumaLink/actions/workflows/ci.yml).
