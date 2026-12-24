# Sceny lokalne

[Dokumentacja](README.md) · [Pierwsze kroki](quickstart.md)

Scena lokalna przechowuje nazwę oraz osobne ustawienia dla każdego wyjścia.
Możesz ustawić światło przy biurku na pomarańczowe, wyłączyć półkę i na
trzecim kontrolerze uruchomić efekt. Zapisane sceny są dostępne bez radia.
Uruchomienie aplikacji, wczytanie sceny i zapis ustawień nie zmieniają światła.

## Tworzenie i edycja

1. [Zapamiętaj urządzenia](configuration.md). Jeśli chcesz wykorzystać
   [grupę](groups.md), wybierz jej członków w zakładce **Grupy**.
2. Otwórz **Sceny**, kliknij **Nowa** i wpisz unikalną nazwę (1–64 znaki).
   **Dodaj cel** wybiera jedno zapisane urządzenie. **Dodaj wybór** kopiuje
   aktualne zaznaczenie bez duplikatów. Późniejsze zmiany składu grupy
   nie modyfikują sceny.
3. Kliknij **Edytuj** przy urządzeniu. Wartości początkowe mogą pochodzić
   z ostatnich udanych zapisów w sesji. Sprawdź podgląd, ponieważ fff0
   nie odczytuje automatycznie bieżącego koloru. Puste pola oznaczają
   brak polecenia. Każdy cel musi mieć co najmniej jedno ustawienie.
4. Wybierz zasilanie i opcjonalną jasność. Możesz określić jeden tryb
   dla wyjścia. RGB przyjmuje kolor w formacie `#RRGGBB`, biel i udział
   ciepłej barwy w CT przyjmują 0–100%. Dla efektu podaj ID z katalogu
   odpowiedniego urządzenia i opcjonalną szybkość. **Scena MELK** oznacza
   tryb fabryczny kontrolera. Można go użyć jako jednego elementu sceny lokalnej.
5. Przed przejściem do kolejnego urządzenia kliknij **Zastosuj do celu**.
   **Zapisz** uwzględnia też bieżący edytowany cel. Poczekaj na komunikat
   „Zapisano”. **Duplikuj** tworzy niezależną kopię zapisanej wersji.
   **Usuń scenę** wymaga potwierdzenia i zachowuje urządzenia.

## Wykonanie

Wybierz scenę z listy i kliknij **Uruchom zapisaną**. Przycisk uruchamia
wersję zapisaną. Gotowe urządzenia pracują równolegle. Dla niedostępnego
powiązanego urządzenia program podejmuje jedną próbę połączenia, korzystając
z bieżącej próby, jeśli ta już trwa. W razie potrzeby wyszukuje urządzenie
według zapisanego powiązania. Ręczne rozłączenie blokuje automatyczną próbę
do jawnego połączenia. Brakujący cel wymaga naprawy powiązania lub edycji sceny.

Limit ważności wynosi 15 sekund od zlecenia i obejmuje wyszukanie oraz GATT.
Po terminie nie rozpoczyna się kolejny zapis. Nowsza scena zastępuje
oczekującą dla wspólnych celów bez przedłużania trwającej próby.
Przed pierwszym zapisem można zmienić samą jasność. Jawne wyłączenie
usuwa oczekujący tryb i pozostawia tylko polecenie wyłączenia.

Każde urządzenie dostaje jeden uporządkowany zestaw. Aplikacja pomija
nieustawione pola i wysyła kolejno jawne włączenie, jasność, szybkość
efektu oraz tryb. Przed pierwszym zapisem sprawdza cały zestaw z profilem
urządzenia i jego katalogiem. Polecenia ręczne czekają na koniec aktywnego
zestawu. **Anuluj scenę** zatrzymuje dalsze kroki. Wysłane zmiany pozostają.

## Odczytywanie raportu

| Wynik | Znaczenie |
|---|---|
| Wysłano | Wszystkie zapisy GATT zakończyły się powodzeniem. Stan światła nie został odczytany. |
| Pominięto | Cel był ręcznie rozłączony, niedostępny, niezgodny lub minął termin. |
| Błąd | Nie udało się wykonać operacji. Sprawdź przyczynę przy urządzeniu. |
| Częściowo wysłano | Część zestawu została wysłana. Pozostałe polecenia zatrzymano. |
| Wynik nieznany | Zapis mógł dotrzeć do kontrolera. Sprawdź światło przed ponowieniem. |
| Anulowano | Operacja została przerwana przed wysłaniem. |
| Zastąpiono | Nowsza scena przejęła oczekujący cel. |

Zaznacz nieudane cele w raporcie i kliknij **Ponów zaznaczone**.
Ponowienie wysyła cały zestaw wybranego celu. Przy nieznanym wyniku
wymagane jest dodatkowe potwierdzenie. Udane cele pozostają bez zmian.

## Testy

```sh
cargo test --locked --bin lumalink local_scenes
cargo test --locked --test session scene
xvfb-run -a cargo test --locked --bin lumalink -- --ignored
```

Dla FemtoVG dodaj `--no-default-features --features femtovg` przed `--bin`
lub `--test`. Testy korzystają z zegara Tokio, symulatora BLE i katalogów
tymczasowych. Obejmują awarię jednego celu, ponowienie, ręczne rozłączenie,
anulowanie, 100 zmian jasności, przekroczenie terminu, kolejność ramek,
dwa katalogi efektów i ponowne otwarcie konfiguracji.
