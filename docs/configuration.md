# Konfiguracja i zapisane urządzenia

[Dokumentacja](README.md) · [Pierwsze kroki](quickstart.md)

## Język interfejsu

Na pasku obok motywu wybierz **Polski** lub **English**. Domyślny język
to polski. W pliku ustawień pole `settings.language` przyjmuje `pl` lub `en`.
Zmiana nie przerywa połączenia, nie wysyła poleceń do kontrolerów i nie
zmienia nazw urządzeń, grup ani scen. W trybie tylko do odczytu wybór
obowiązuje do zamknięcia programu.

## Motyw

Lista **Motyw** na górnym pasku zmienia wygląd aplikacji od razu.
Na wąskim ekranie wybierz listę po prawej stronie języka.
W konfiguracji pole `settings.theme` przyjmuje następujące wartości.

| Opcja | Wartość | Wygląd |
|---|---|---|
| Systemowy | `system` | Zgodny z ustawieniami systemu |
| Jasny | `light` | Jasne tło i ciemny tekst |
| Ciemny | `dark` | Grafitowe tło i jasny tekst |
| OLED | `oled` | Czarne tło `#000000` i ciemne kontrolki |

Motyw zmienia tylko wygląd okna. Kolor wysyłany do kontrolera pozostaje taki sam.
W trybie tylko do odczytu zmiana obowiązuje do zamknięcia programu.

## Obsługa

1. Wybierz **Szukaj**, a po skanie wskaż kontroler na górnej liście.
   Otwórz **Zapisane**, wpisz nazwę (1–64 znaki) i wybierz **Zapamiętaj jako nowe**.
   Odczekaj do komunikatu „Zapisano”.
2. Po restarcie zakładka **Zapisane** jest dostępna także bez radia.
   Program odtwarza język, motyw i wybór zapisanego urządzenia. Skan i połączenie
   uruchamiasz ręcznie. Polecenia sterujące nie są odtwarzane.
3. Po zmianie adresu lub adaptera wybierz zapisany wpis, a następnie
   odpowiedni wynik skanu na górze. Sprawdź oba identyfikatory, wybierz
   **Powiąż ponownie / zapisz nazwę** i potwierdź zmianę. Przy tej samej
   parze adapter–urządzenie przycisk tylko aktualizuje wpis.
   Zmiana powiązania zachowuje identyfikator aplikacji.
   Ten sam kontroler nie może należeć do dwóch wpisów pod jednym powiązaniem.
   Jeśli dwa urządzenia mają tę samą nazwę, sama nazwa nie rozstrzyga wyboru.

## Plik lokalny

- Linux używa `$XDG_CONFIG_HOME/lumalink/config.json`. Przy braku bezwzględnej
  ścieżki XDG używa `$HOME/.config/lumalink/config.json`.
- Windows używa `%LOCALAPPDATA%\LumaLink\config.json`.

Plik zawiera nazwy i identyfikatory Bluetooth. Usuń je przed udostępnieniem
pliku. [Serde](../src/config.rs) zapisuje wersję 5, ustawienia widoku,
rekordy urządzeń, [grupy](groups.md) i [sceny lokalne](scenes.md). Trwały identyfikator ma postać UUID v4. Wskazówka
profilu nie zastępuje rozpoznania z bieżącego skanu ani kontroli GATT.
Stan sesji, wyniki skanów, kolejki i poziomy suwaków pozostają w pamięci.

```json
{
  "version": 5,
  "config": {
    "settings": { "theme": "system", "language": "pl", "selected": null },
    "devices": [],
    "groups": [],
    "scenes": []
  }
}
```

Wcześniejsze etapy nie tworzyły pliku. Wejściowy format migracji v1 zawiera
pola `version` i `devices` na głównym poziomie. Migracja dodaje domyślne
ustawienia i zachowuje oryginalne bajty w `config.v1.bak`. Migracja z v2
zachowuje ustawienia i urządzenia oraz tworzy kopię `config.v2.bak`.
Oba formaty otrzymują pustą listę grup. Migracja z v3 zachowuje także
grupy i zapisuje oryginał w `config.v3.bak`. Migracje z wersji 1–3 dodają
pustą listę scen. Przy migracji z v4 program zachowuje także sceny
i tworzy `config.v4.bak`. Wersja 5 dodaje język interfejsu. Starsza
aplikacja nie odczyta pliku v5. Przed powrotem do starszej wersji zamknij
program, zachowaj bieżący plik i przywróć odpowiednią kopię jako `config.json`.

Istniejąca kopia o innej zawartości
blokuje migrację. Uszkodzony dokument, nieobsługiwana wersja lub błędne
dane włączają tryb tylko do odczytu. Po naprawie pliku uruchom program ponownie.

[Wątek zapisu](../src/library.rs) scala oczekujące zmiany. Przed podmianą
synchronizuje plik tymczasowy w katalogu docelowym i sprawdza, czy od odczytu
zawartość oryginału się zmieniła. To sprawdzenie nie zastępuje blokady między
procesami. Używaj jednej instancji do edycji. Po błędzie usuń przyczynę
i wybierz **Ponów zapis**. Zamknięcie czeka na wynik ostatniego zapisu.

## Kopia zapasowa, zasobnik i CLI

- **Eksport i import (v0.4.0)**: w zakładce **Zapisane** możesz zapisać kopię konfiguracji do wskazanego pliku JSON (z opcjonalnym usunięciem powiązań BLE i identyfikatora adaptera do przeniesienia na inny komputer) oraz przywrócić konfigurację po potwierdzeniu.
- **Zasobnik systemowy i pojedyncza instancja (single-instance)**: pole `settings.minimize_to_tray` (domyślnie `false`) włącza ikonę w zasobniku i ukrywa okno przy zamknięciu przyciskiem `X`. Flaga `--tray` uruchamia LumaLink od razu ukryty w zasobniku. Ponowne uruchomienie `lumalink` z menu pulpitu lub terminala wykrywa działającą instancję przez lokalne IPC i natychmiast przywołuje jej okno bez uruchamiania duplikatu. Ustawienia zasobnika, autostartu, zdarzeń pulpitu (blokada, odblokowanie, uśpienie — w tym wyzwalanie scen lokalnych) i harmonogramów znajdują się na dedykowanej stronie **Automatyzacja**.
- **Bezokienkowy CLI (`lumalink ctl`)**: korzysta z tego samego pliku `config.json` (lub ścieżki z `--config PATH`) przed inicjalizacją GUI:
  - `lumalink ctl list [--json]`
  - `lumalink ctl scene <NAZWA>`
  - `lumalink ctl power <on|off> (--device NAZWA | --group NAZWA | --all)`
  - `lumalink ctl rgb <#RRGGBB> [--brightness 0-100] (--device NAZWA | --group NAZWA | --all)`
  - `lumalink ctl brightness <0-100> (--device NAZWA | --group NAZWA | --all)`

## Weryfikacja

```sh
cargo test --locked --bin lumalink
xvfb-run -a cargo test --locked --bin lumalink -- --ignored
```

Dla FemtoVG dodaj `--no-default-features --features femtovg` przed `--bin`.
Testy używają katalogów tymczasowych. Symulują brak miejsca po zapisaniu
fragmentu dokumentu i wymuszają nieudaną podmianę pliku na katalog.
Sprawdzają bajty oryginału, sprzątanie i ponowienie zapisu. Test Slint
korzysta z symulatora BLE i wymaga pulpitu lub Xvfb.

## Harmonogram i zmiana czasu

Edytor harmonogramów, współrzędnych geograficznych NOAA (działających w 100%
offline) oraz zdarzeń pulpitu (`on_lock`, `on_unlock`, `on_suspend` z możliwością
wyboru scen lokalnych) jest dostępny na stronie **Automatyzacja**.

Brak współrzędnych lub wschodu/zachodu danego dnia (np. dzień polarny) pomija
tylko ten termin bez blokowania reguł godzinowych. Planista sprawdza dziś i
siedem kolejnych dni. Jeśli nie znajdzie żadnego zdarzenia, czeka na zmianę
konfiguracji, wybudzenie systemu lub ponowne uruchomienie.

**Obsługa DST i wznowienia systemu (v0.5.0).** Planista przelicza każdą
lokalną datę i godzinę na dokładny znacznik czasu UTC z użyciem reguł strefy
czasowej systemu operacyjnego (`localtime_r` na Linuksie,
`SystemTimeToTzSpecificLocalTime` na Windows — bez zewnętrznych zależności):

- **Zmiana wiosenna (pominięta godzina, np. 02:30 w dniu przejścia 02:00 → 03:00):**
  reguła wykonuje się raz w najbliższym istniejącym momencie po skoku (03:00).
- **Zmiana jesienna (powtórzona godzina, np. 02:30):** reguła wykonuje się raz
  przy pierwszym wystąpieniu (czas letni) i nie powtarza się godzinę później.
- **Wznowienie systemu (`Resume`) i zmiana strefy:** wybudzenie z uśpienia
  (`PrepareForSleep(false)` / `PBT_APMRESUMEAUTOMATIC`) natychmiast przelicza
  kolejne zdarzenie; dodatkowo planista budzi się co najwyżej raz na godzinę,
  aby uwzględnić ewentualną zmianę strefy czasowej. Akcje przegapione podczas
  uśpienia nie są nadrabiane.
