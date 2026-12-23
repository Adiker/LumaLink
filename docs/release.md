# Odbiór próbnego wydania 0.1.0

Pakiety Software dla x86-64. Publikacja wymaga oddzielnej decyzji.
Instrukcje dla użytkownika są w [pierwszych krokach](quickstart.md)
i [opisie instalacji](packaging.md).

## Dowody dla fff0

| Rodzina | Przykładowy ślad po znalezieniu FFF0 i zapisywalnego FFF3 | Dowód i granice |
|---|---|---|
| MELK | MELK-OA21 A1 → Main → włącz → FFF3 `7E0404010001FF00EF` | wektor oa21-15, obserwacja [F6 Linux](f6-linux.md) dla zasilania, bez osobnej bieli i CT |
| Lotus | ELK-BLEDOM → Main → efekt 135 → FFF3 `7E05038703FFFF00EF` | wektor ts-36, brak próby fizycznej |
| Lotus INTRO | ELK-INTRO → Main → włącz → FFF3 `7E0404FF0001FF00EF` | wektor ts-25, brak próby fizycznej |

To przykłady z [wektorów](../tests/fixtures/fff0/vectors.json).
[Identyfikacja i GATT](fff0-identification.md) oraz [koder](fff0-encoding.md)
obejmują też flagi możliwości. [F6](f6.md) rozróżnia symulację, zapis i obserwację.
[Windows F6](f6-windows.md) pozostaje otwarte. [Budżety](budgets.md) zawierają
przekroczenia pamięci w spoczynku przy większej skali i niezmierzone próby.
Testy startu pakietów nie zastępują 20 zimnych startów po restartach.

## Dla dewelopera

- [Model](model.md), [transport](transport.md), [sesje i maszyna stanów](sessions.md),
  [panel](panel.md), [konfiguracja](configuration.md), [grupy](groups.md)
  i [sceny](scenes.md) opisują podział odpowiedzialności.
- [Odtworzenie wzorców TypeScript](fff0-vectors.md), [testy i budowa](building.md),
  [BLE](ble.md) oraz [audyt licencji](licensing.md) opisują przygotowanie
  danych, testy sprzętu i kontrolę deklaracji.
- Przed wydaniem sprawdź wersję Cargo, lockfile, noty i CHANGELOG. Dla tej
  samej rewizji wymagaj sukcesu CI i Packages. Testy próbne na gałęzi
  nie tworzą tagu ani wydania. Nie publikuj przy brakach w wynikach.
- Pobierz pięć zaufanych artefaktów Packages do katalogu o podkatalogach
  source, aur, appimage, deb i nsis. Na Linuksie potrzebne są GNU tar,
  zstd, dpkg-deb, 7z, Python 3.11+ i Cargo. Weryfikator uruchamia AppImage.
  W razie potrzeby przywróć mu prawo wykonywania.

```sh
gh run download "$RUN_ID" --dir "$DEST"
chmod +x "$DEST"/appimage/*.AppImage
python3 packaging/verify.py "$DEST" "$COMMIT"
mkdir "$DEST/rebuild"
tar xzf "$DEST"/source/lumalink-*.tar.gz --strip-components=1 -C "$DEST/rebuild"
(cd "$DEST/rebuild" && cargo build --release --frozen && target/release/lumalink --version)
```

Odbuduj w środowisku z [zależnościami](building.md) i pustym CARGO_HOME,
bez sieci. Porównaj wersję, osadzoną rewizję, wykazy, biblioteki i działanie.
Różne narzędzia systemowe lub strip mogą zmienić bajty programu.
Powtórz próbę instalacji i usuwania według [procedury](packaging.md).

## Start

Na pustym Xvfb uruchom [procedurę](budgets/method.md) z
`scripts/budget_start.py` dla binariów z Arch i DEB oraz pliku AppImage.
Zapisz odpowiednio aur.json, deb.json i appimage.json. Dołącz startup.json
z NSIS. Uruchom `python3 scripts/package_start.py KATALOG`.
Po rozgrzewce przypada 30 prób na warunek. P95 to 29. wynik po sortowaniu.
Linux mierzy pełny obraz i reakcję na „Zapisane”. Windows na koncie
standardowym mierzy od Start-Process do odpowiedzi widocznego okna
na WM_NULL, bez weryfikacji pikseli. Nie porównuj tych miar bezpośrednio.

## Warunki publikacji

Zachowaj razem źródła, pliki SHA256SUMS, pakiety, wykazy, noty i raporty.
Po odrębnym zleceniu powtórz weryfikację dla tagu zgodnego z wersją,
sprawdź dostępność źródeł z adresu PKGBUILD i użyj dostępnych podpisów.
Nigdy nie podmieniaj archiwum źródeł automatycznym ZIP z GitHuba.
