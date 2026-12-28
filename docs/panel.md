# Panel sterowania FFF0

[Dokumentacja](README.md) · [Pierwsze kroki](quickstart.md)

Uruchom aplikację, wybierz **Szukaj**, własny kontroler i **Połącz**.
[Profil](fff0-identification.md) pochodzi z bieżącego skanu. Zmiana
nazwy użytkownika nie dodaje funkcji. Przyciski wysyłające polecenia
wymagają gotowej sesji z zapisywalną charakterystyką FFF3 w FFF0.
Wybranie zakładki, zmiana motywu i otwarcie diagnostyki nie wysyłają ramek.

## Obsługa

| Widok | Działanie |
|---|---|
| Kolor | Pole nasycenia i wartości, pasek odcienia oraz suwaki RGB, S i V zmieniają jedną próbkę. Wpisz np. `#FF7020` i naciśnij Enter. Przy aktywnej sesji Enter wysyła kolor. Bez połączenia aktualizuje tylko podgląd. |
| Ostatnie kolory | Do sześciu ostatnich kolorów wybranych do wysłania w bieżącym uruchomieniu. Kliknięcie próbki przywraca ją w edytorze. |
| Jasność i zasilanie | Dostępne niezależnie od zakładki. Jasność urządzenia nie zmienia składowych RGB. |
| Biel | W steruje osobnym kanałem bieli. CT ustawia względne udziały ciepłego i zimnego kanału, których suma wynosi 100%. |
| Efekty | Filtruj po fragmencie nazwy lub grupy albo wpisz dziesiętny ID. Wybierz pozycję (albo przewiń listę kółkiem myszy) i kliknij **Uruchom**; przy włączonej opcji **Wysyłaj na żywo** zmiana pozycji wysyła efekt od razu. Szybkość wysyła się osobno. |
| Sceny sprzętowe | Osobna lista w zakładce efektów MELK. Wybór uruchamia funkcję kontrolera po kliknięciu **Uruchom** lub od razu przy włączonej opcji **Wysyłaj na żywo**. |
| Mikrofon | Włączenie i wyłączenie mikrofonu kontrolera, czułość i numer profilu EQ to osobne polecenia. Aplikacja nie używa mikrofonu komputera. |

Tryb na żywo grupuje edycje przez 60 ms. Wysyła ostatnią wartość każdej
niezależnej regulacji. Kolor, biel, CT, efekt, scena sprzętowa i EQ wybierają
jeden tryb wyjścia, więc wygrywa ostatni wybór. Czułość i EQ można zmieniać
na żywo. Włączanie i wyłączanie mikrofonu wymaga kliknięcia przycisku.
Kółko zmienia suwak o 5 jednostek, EQ o 1, a listę o jedną pozycję.

### Dostępność według profilu

| Profil | W | CT | Efekty | Szybkość efektu | Sceny sprzętowe | Mikrofon | Odczyt stanu GATT |
|---|---|---|---:|---|---|---|---|
| MELK-OA21 A1 | nie | nie | 213 | tak (osobna ramka) | 28 | tak | brak |
| Pozostałe MELK | wg nazwy | wg nazwy | 213 | tak (osobna ramka) | 28 | tak | brak |
| Lotus (ELK, XSL, CLK) | tak | tak | 29 | tak (osobna ramka) | brak | tak | brak |
| Triones / Magic Home | tak | nie | 20 | tak (w ramce efektu) | brak | nie | opcjonalny (`FFD4` / `FFE4`) |
| LEDnetWF SIMPLE | wg modelu | wg modelu | 20–23 | tak (w ramce efektu) | brak | wybrane modele | opcjonalny (`FF02`) |
| Govee BLE (RGB / RGBIC) | nie | nie | — | nie | brak | nie | opcjonalny (`2b10`) |

Tabela opisuje możliwości sterownika. [Odbiór F6 na Linuksie](f6-linux.md)
potwierdził na jednym OA21 działanie mikrofonu i sceny Candlelight #4.
Pozostałe sceny sprzętowe wymagają odrębnych prób. Identyfikator efektu ma znaczenie
w obrębie właściwej rodziny i rodzaju polecenia. [Koder](fff0-encoding.md)
ponownie sprawdza profil przed zapisem.

## Klawiatura i skala

Tab i Shift+Tab zmieniają fokus. Na suwaku użyj strzałek w lewo i w prawo albo kółka myszy.
Enter w polu HEX zatwierdza sześć cyfr szesnastkowych z opcjonalnym znakiem
`#`. Escape zamyka dodatkowy widok, anuluje oczekujące potwierdzenie,
skanowanie lub łączenie, a w panelu przywraca zakładkę koloru.
[Konfiguracja](configuration.md#motyw) zapamiętuje motyw systemowy, jasny, ciemny lub OLED.
Po zmianie widoku przewijanie wraca na początek strony.
Przy małej wysokości można przewijać zawartość. Od 1100 jednostek logicznych
diagnostyka mieści się obok sterowania.

## Diagnostyka, automatyzacja i pomoc

**Diagnostyka** pokazuje rodzinę, funkcje, stan sesji GATT, renderer, skalę,
wybór adaptera Bluetooth i ostatnie zdarzenia. Historia obejmuje do 256 komunikatów
w pamięci, bez nazw, adresów, identyfikatorów BLE ani surowych ramek. Komunikat o
wysłaniu oznacza zakończenie zapisu przez transport. Po niepewnym wyniku sprawdź
stan światła przed ręcznym ponowieniem.

**Automatyzacja** (osobna zakładka na dolnym pasku) gromadzi ustawienia zasobnika
systemowego, autostartu, zdarzeń pulpitu (blokada, odblokowanie, uśpienie — z
obsługą scen lokalnych), lokalizacji NOAA oraz edytor harmonogramów offline.

**Licencje i kod źródłowy** udostępnia wersję aplikacji, pełny tekst GPLv3,
noty autorów i licencje z repozytorium bez połączenia z siecią. Przycisk
otwierający źródła korzysta z przeglądarki systemowej. Czysta kompilacja
z Git wskazuje konkretny commit. Dla niezapisanych zmian lub źródeł bez
metadanych Git widoczny jest adres projektu z oznaczeniem wersji roboczej.

## Odtworzenie testów

```sh
cargo fmt --all -- --check
for renderer in software femtovg; do
  cargo clippy --locked --no-default-features --features "$renderer" --all-targets -- -D warnings
  cargo test --locked --no-default-features --features "$renderer"
  xvfb-run -a cargo test --locked --no-default-features --features "$renderer" --bin lumalink -- --ignored
done
```

Ostatnie polecenie wymaga Xvfb na Linuksie. Na aktywnym pulpicie wystarczy
pominąć `xvfb-run -a`. [Test GUI](../src/control_tests.rs) sprawdza zmianę
skali tego samego okna, integrację z symulatorem BLE i odrzucenie błędnego HEX.
[Testy panelu](../src/panel.rs) sprawdzają wszystkie 270 wpisów katalogów,
rodziny i rodzaje efektów, polecenia bieli, szybkości i mikrofonu, komunikaty
błędów oraz treść licencji. Aby sprawdzić klawiaturę bez radia, wpisz
`FF7020`, naciśnij Enter, Tab, strzałkę w lewo i Shift+Tab. Oczekiwany HEX
to `#FE7020`. Sprawdź również powrót z licencji przez Escape.

## Wynik lokalny Etapu 12

- Linux, Software i FemtoVG osobno — 76 zaliczonych testów standardowych
  oraz jeden test GUI uruchomiony osobno w Xvfb. Próba porzucenia skanu
  na fizycznym adapterze pozostała pominięta. Obie kompilacje przeszły
  Clippy i sprawdzenie grafu zależności.
- Dla obu rendererów próba okna w Xvfb dała 1200×800, 1500×1000,
  1800×1200 i 2400×1600 pikseli przy skali 100%, 125%, 150% i 200%.
  Test integracyjny dodatkowo przekazał do tego samego okna zdarzenia zmiany
  skali. Fizycznego przenoszenia między monitorami nie sprawdzano.
- W Xvfb wykonano próbę klawiatury, zmiany motywu oraz diagnostyki przy
  niedostępnym D-Bus. Sprawdzono okno 680×480 i długą polską nazwę.
  Testy automatyczne obejmują też odmowę dostępu, timeout, utratę połączenia
  i niezgodne GATT.
- Windows MSVC pod Wine — po 13 zaliczonych testów aplikacji z GUI dla
  Software i FemtoVG. Xvfb zgłosił brak DRI3. Wynik nie potwierdza akceleracji
  sprzętowej, zachowania natywnego pulpitu Windows ani GATT przez WinRT.
