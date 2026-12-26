# Pakiety LumaLink

[Dokumentacja](README.md) · [Pierwsze kroki](quickstart.md) · [Wydania](https://github.com/Adiker/LumaLink/releases)

Pobierz pakiet dla swojego systemu i porównaj jego sumę SHA-256 z wpisem
w pliku `SHA256SUMS` z tego samego wydania. Przykłady dotyczą wersji 0.2.0.
Dla nowszych wydań użyj nazwy pobranego pliku.

## Instalacja i aktualizacja

### Arch Linux

Wybierz [wariant AUR](#trzy-warianty-aur) albo zainstaluj gotowy pakiet przez `sudo pacman -U ./lumalink-0.2.0-1-x86_64.pkg.tar.zst`.
Przy aktualizacji użyj nowszego pakietu. Usuwanie przez
`sudo pacman -R lumalink`. Receptura pobiera źródła z GitHub Releases.

### Ubuntu 24.04 amd64

Zainstaluj przez
`sudo apt install ./lumalink_0.2.0_amd64.deb`. Tak samo zainstaluj
nowszą wersję. Usuń przez `sudo apt remove lumalink`. Zależności ustala
dh_shlibdeps wraz z listą bibliotek ładowanych dynamicznie i BlueZ.
DEB i pakiet Arch dodają ikonę, wpis menu oraz polecenie `lumalink`.
Teksty licencji znajdują się w `/usr/share/licenses/lumalink`.

### AppImage

Bazą kompilacji jest Ubuntu 24.04. Aplikacja korzysta z
systemowych D-Bus, Fontconfig, bibliotek pulpitu i usługi BlueZ.
Po rozpakowaniu artefaktu nadaj prawa wykonywania. Instalacja lub
aktualizacja przy zamkniętym programie w wybranym katalogu użytkownika:

```sh
mkdir -p "$HOME/.local/bin"
install -m755 LumaLink-0.2.0-x86_64.AppImage "$HOME/.local/bin/LumaLink.new"
mv -f "$HOME/.local/bin/LumaLink.new" "$HOME/.local/bin/LumaLink.AppImage"
"$HOME/.local/bin/LumaLink.AppImage"
```

Bez FUSE dodaj `--appimage-extract-and-run`. Aby przeczytać komplet
not, uruchom z pustego katalogu z opcją `--appimage-extract` i otwórz
`squashfs-root/usr/share/licenses/lumalink`. Odinstalowanie polega na
usunięciu zainstalowanego pliku AppImage. Usuń też własną kopię
rozpakowaną do inspekcji, jeśli została utworzona.

### Windows x64

Uruchom `LumaLink-0.2.0-x64.exe`. Instalator NSIS
żąda poziomu użytkownika i tworzy skrót w menu Start. Pliki oraz
licencje znajdują się w `%LOCALAPPDATA%\Programs\LumaLink`.
Przed aktualizacją zamknij LumaLink i uruchom nowszy instalator.
Usuń z poziomu ustawień aplikacji Windows lub przez Uninstall.exe.
Pakiet testowy nie ma podpisu Authenticode.

### Plik konfiguracji

Konfiguracja pozostaje poza katalogiem instalacji. Linux używa
`$XDG_CONFIG_HOME/lumalink/config.json` lub `~/.config/lumalink/config.json`,
a Windows `%LOCALAPPDATA%\LumaLink\config.json`.

## Trzy warianty AUR

Wybierz jeden pakiet. Wszystkie instalują polecenie `lumalink`, ikonę
`lumalink` i plik `lumalink.desktop`. Identyfikator Wayland i klasa X11
pozostają takie same po zmianie wariantu. Plasma używa ich do powiązania
okna z ikoną w przełączniku Alt+Tab. Zamknij aplikację przed zmianą pakietu.

| Pakiet | Instalacja | Źródło |
|---|---|---|
| lumalink | `yay -S lumalink` | Stabilne źródła z wydania, budowa offline po pobraniu |
| lumalink-bin | `yay -S lumalink-bin` | Gotowy pakiet Arch z tego samego wydania, bez kompilacji Rust |
| lumalink-git | `yay -S lumalink-git` | Bieżący main, zależności z Cargo.lock, wersja z tagu i rewizji |

Warianty -git i -bin udostępniają nazwę lumalink i deklarują konflikt z nią.
Przy zmianie zaakceptuj zastąpienie poprzedniego pakietu. Konfiguracja
pozostaje w tym samym katalogu. Aby sprawdzić nowe commity wersji Git,
użyj `yay -Syu --devel`.

## Przygotowanie pakietów

[Packages](../.github/workflows/packages.yml) przygotowuje pliki do testów dla
x86-64 z rendererem Software. Workflow nie tworzy wydania i nie wysyła
PKGBUILD do AUR. Identyfikator `REVISION` w źródłach i zainstalowanych
plikach wskazuje commit, z którego zbudowano program. Okno „Licencje i kod
źródłowy” pokazuje ten sam identyfikator w adresie repozytorium.

### Zawartość artefaktów CI

- `source` zawiera archiwum `lumalink-<wersja>.tar.gz`, CHANGELOG.md i SHA256SUMS.
  Obejmuje Cargo.lock, katalog vendor z pakietami Cargo, konfigurację
  źródeł offline, skrypty budowy, testy, UI i noty. Archiwum utworzone
  automatycznie przez GitHub z samego tagu nie zawiera vendor.
- `aur`, `appimage`, `deb` i `nsis` są niezależnymi zadaniami po
  weryfikacji wspólnych źródeł. Każde zwraca własny plik SHA256SUMS,
  COMPONENTS.tsv, ASSETS.tsv oraz pakiet. Po rozpakowaniu artefaktu sprawdź sumy
  w jego katalogu przez `sha256sum -c SHA256SUMS` (na Windows w Git Bash).
- W wykazie R oznacza graf wykonawczy, B zależności narzędzi budowy.
  Nazwy, wersje i deklaracje pochodzą ze sprawdzanej tabeli Software.
  Sumy pakietów Cargo odpowiadają Cargo.lock i metadanym vendora.
  DEPENDENCIES.txt zbiera teksty licencji z pakietów i dodatkowe noty.
  Biblioteki dostarczane przez system pozostają jego zależnościami.
  [Kontrola pakietów](licensing.md) obejmuje też fonty, XML i runtime.
  AppImage ma siedem dodatkowych archiwów źródłowe. NSIS zawiera startup.json
  obok instalatora. [Odbiór](release.md) opisuje interpretację wyników.

### Automatyczna publikacja lumalink i lumalink-bin

[Publish AUR packages](../.github/workflows/aur.yml) uruchamia się po
opublikowaniu stabilnego wydania GitHub z tagiem `vX.Y.Z`. Przed publikacją
dołącz do szkicu wydania `lumalink-X.Y.Z.tar.gz` z zadania source,
`lumalink-X.Y.Z-1-x86_64.pkg.tar.zst` i `SHA256SUMS` z sumami obu plików.

Dwa niezależne zadania korzystają z szablonów z main, sprawdzają SHA-256
i budują pakiety bez dostępu do sieci w Arch Linux. Dla lumalink workflow
kompiluje źródła przez Cargo i porównuje REVISION z archiwum. Dla lumalink-bin
porównuje plik wykonywalny z oryginałem. Po sprawdzeniu metadanych każdy
wariant wysyła tylko PKGBUILD i .SRCINFO do swojego repozytorium AUR.
Publikacja lumalink-git pozostaje ręczna.

Aby ponowić publikację, uruchom z main
`gh workflow run aur.yml --ref main -f tag=v0.3.0`, podając właściwy tag.
Identyczna wersja i receptura kończą zadanie bez commita. Rozbieżności dla tej
samej wersji lub próba cofnięcia wersji powodują błąd.

Środowisko GitHub Actions `aur` dopuszcza gałąź main i tagi `v*`.
Sekret `AUR_SSH_KEY` zawiera osobny klucz prywatny SSH, którego klucz
publiczny musi znajdować się na koncie opiekuna w AUR. Klucz hosta AUR
jest zapisany w workflow.

### Receptury AUR

Do próby przed wydaniem umieść zweryfikowane archiwum z zadania source
obok PKGBUILD. Sprawdź PKGBUILD i .SRCINFO. Uruchom `makepkg -si` jako zwykły użytkownik.

Do przygotowania stabilnych receptur uruchom `bash packaging/aur.sh PLIK KATALOG`
osobno dla archiwum źródeł i pliku .pkg.tar.zst z wydania. Użyj różnych
katalogów. Sprawdź SHA-256 z wydaniem i wygenerowane .SRCINFO.
Dla wersji Git skopiuj packaging/PKGBUILD-git jako PKGBUILD, uruchom
`makepkg`, a następnie `makepkg --printsrcinfo > .SRCINFO`. Publikuj tylko
PKGBUILD i .SRCINFO w odpowiednim repozytorium AUR.

### Powtórzenie odbioru

Budowa archiwum wymaga czystego checkoutu, Pythona 3.11+, GNU tar i Cargo.
Uruchom `python3 packaging/source.py`. Po rozpakowaniu archiwum zbuduj
program poleceniem `cargo build --release --frozen` z zainstalowanym
[toolchainem i bibliotekami systemowymi](building.md). Budowa AppImage
dodatkowo używa rsvg-convert i pobiera dwa narzędzia według identyfikatorów i sprawdza ich SHA-256.

Procedury testowe w packaging są przeznaczone dla jednorazowych maszyn
lub kontenerów. Zmieniają wersję tylko w rozpakowanej kopii. Wersja
`0.2.0-rc.1` to próbka utworzona z tych samych źródeł. Test obejmuje zmianę
wersji, uruchomienie obu plików wykonywalnych, odczyt not i usunięcie.
Konfigurację testową porównuje się bajtowo lub przez SHA-256. Próba nie
obejmuje migracji historycznego formatu ustawień. NSIS dodatkowo instaluje
program ponownie. Na jednorazowej maszynie Windows CI tworzy tymczasowe
konto standardowe do próby NSIS i sprawdza diagnostykę braku aktywnego
adaptera przez ble_probe. Weryfikacja fizycznego BLE wymaga radia i kontrolera.
