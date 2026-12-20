# Etap 11 · Konfiguracja i urządzenia

## Obsługa

1. Wybierz **Szukaj**, a po skanie wskaż kontroler na górnej liście.
   Otwórz **Zapisane**, wpisz nazwę (1–64 znaki) i wybierz **Zapamiętaj jako nowe**.
   Odczekaj do komunikatu „Zapisano”.
2. Po restarcie zakładka **Zapisane** jest dostępna także bez radia.
   Program odtwarza motyw i wybór zapisanego urządzenia. Skan i połączenie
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
pliku. [Serde](../src/config.rs) zapisuje wersję 4, ustawienia widoku,
rekordy urządzeń, [grupy](groups.md) i [sceny lokalne](scenes.md). Trwały identyfikator ma postać UUID v4. Wskazówka
profilu nie zastępuje rozpoznania z bieżącego skanu ani kontroli GATT.
Stan sesji, wyniki skanów, kolejki i poziomy suwaków pozostają w pamięci.

```json
{
  "version": 4,
  "config": {
    "settings": { "theme": "system", "selected": null },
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
grupy i zapisuje oryginał w `config.v3.bak`. Każda migracja do v4 dodaje
pustą listę scen. Istniejąca kopia o innej zawartości
blokuje migrację. Uszkodzony dokument, nieobsługiwana wersja lub błędne
dane włączają tryb tylko do odczytu. Po naprawie pliku uruchom program ponownie.

[Wątek zapisu](../src/library.rs) scala oczekujące zmiany. Przed podmianą
synchronizuje plik tymczasowy w katalogu docelowym i sprawdza, czy od odczytu
zawartość oryginału się zmieniła. To sprawdzenie nie zastępuje blokady między
procesami. Używaj jednej instancji do edycji. Po błędzie usuń przyczynę
i wybierz **Ponów zapis**. Zamknięcie czeka na wynik ostatniego zapisu.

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
