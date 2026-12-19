# Etap 08 · Sesje i kolejki fff0

[Sesja](../src/app/session.rs) przyjmuje rozpoznanego kandydata, trwały
DeviceId i implementację Link. Właściciel urządzeń tworzy jeden uchwyt
Session na fizyczny kontroler w środowisku Tokio. Osobne zadanie przejmuje
Link i zwraca go po zakończeniu. W testach używamy [symulatora](transport.md).
[Adapter systemowy](ble.md) jest dostępny od Etapu 09.

## Wykrywanie i połączenie

[Zbieranie obserwacji](../src/app/scan.rs) grupuje dane po parze adapter
i identyfikator systemowy. Zachowuje ostatnie niepuste nazwy oraz uzupełnia
dane reklamowe. Wywołujący przekazuje sygnał anulowania i czeka na zakończenie
collect, w tym stop. Przy porzuceniu skanera systemowego dodatkowe sprzątanie wymaga działającego środowiska Tokio.

Sesja sprawdza powiązanie i nazwę przed próbą. Polecenia i jawne connect
współdzielą bieżącą próbę. Kolejność stanów to Offline → Connecting →
Discovering → Initializing → Ready. Kontrola [GATT](fff0-identification.md)
wymaga zapisywalnego FFF3 w FFF0. Powód odrzucenia zawiera pole gatt_error.
Inicjalizacja fff0 nie wysyła danych. Status można odczytać przez status
lub obserwować przez observe. Obserwator dostaje najnowszy stan i może
pominąć stany przejściowe.

| Parametr | Wartość w testach |
|---|---:|
| Okno skanowania | 10 s |
| Łączenie | 15 s |
| Odkrywanie usług | 20 s |
| Pojedynczy zapis | 5 s |
| Zamykanie połączenia lub skanera | 5 s |
| Minimalny odstęp między początkami zapisów | 5 ms |

Są to limity wstępne. Polecenie otrzymuje dodatkowo własny bezwzględny
termin Tokio Instant uwzględniający czas w kolejce. Po terminie nie wolno
rozpocząć kolejnego zapisu. Upływ terminu w trakcie zapisu oznacza niepewny
wynik. Sesja nie ponawia zapisu ani nie uruchamia pętli ponownych połączeń.

## Kolejka i wyniki

- try_send zgłasza pojedynczą zmianę, try_batch chroni kolejność zestawu.
  [Kolejka](../src/app/queue.rs) przyjmuje do 32 oczekujących operacji
  poza aktywną. Jeden zestaw zawiera 1–8 poleceń. Są to lokalne wartości
  początkowe. Przepełnienie zwraca Busy, błędny rozmiar daje InvalidBatch.
- Oczekującą wartość suwaka można zastąpić nowszą dla tego samego parametru
  i wyjścia, również przy pełnej kolejce. Zmiana trybu, zasilanie, mikrofon
  i zestaw wyznaczają granice scalania. Zastąpiona operacja dostaje Superseded.
- Koder sprawdza cały zestaw przed pierwszym zapisem. Jedna ramka oznacza
  jeden zapis. Przed kolejnym zapisem poprzedni musi się zakończyć. W trakcie
  oczekiwania na transport sesja nie blokuje kolejki drugiego urządzenia.
- Przyjęcie operacji zwraca odbiornik pojedynczego OperationResult.
  Identyfikator operacji nadaje wywołujący. Rezygnacja z odbioru wyniku
  nie anuluje operacji. cancel usuwa oczekujące polecenia o podanym ID
  i zatrzymuje dalsze kroki aktywnego zestawu. Operacja może mieć wynik
  Cancelled, PartiallySent lub Unknown zależnie od postępu. last_completed
  opisuje ostatni zakończony krok. Sent potwierdza jedynie sukces transportu.

## Rozłączenie i stare zdarzenia

Ręczne disconnect blokuje automatyczne łączenie do jawnego connect.
Zdarzenie utraty połączenia przekazuje generację do lost. Wcześniejsza
generacja nie może zamknąć nowszej sesji. Niewysłane kroki nie przechodzą
na nowe połączenie.

Po anulowaniu lub przekroczeniu czasu łączenia wynik polecenia jest dostępny
od razu. Dopóki poprzednie wywołanie connect może jeszcze się udać,
draining blokuje kolejną próbę wynikiem Busy. Spóźniony sukces prowadzi
wyłącznie do zamknięcia łącza. Jeśli transport nigdy nie rozstrzygnie próby,
blokada trwa do zamknięcia właściciela sesji. Po zamknięciu uchwytu należy
zaczekać na zwrócony JoinHandle przed ponownym użyciem transportu.

## Odtworzenie odbioru

[Testy integracyjne](../tests/session.rs) używają zatrzymanego zegara Tokio.
Obejmują drogę od skanu do zapisu, kontrole negatywne GATT, anulowanie,
utratę połączenia, pełną kolejkę, serię 100 zmian jasności i niezależność
dwóch kontrolerów o identycznej nazwie. Przykładowe początki zapisów RGB,
efektu i RGB to 9, 14 i 23 ms. Drugi zapis trwa 9 ms, więc trzeci czeka
na jego zakończenie.

```sh
cargo test --frozen --test session
cargo test --frozen --no-default-features --features femtovg --test session
```
