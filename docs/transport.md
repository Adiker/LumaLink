# Etap 07 · Symulator transportu BLE

[Kontrakty transportu](../src/transport/api.rs) korzystają z typów modelu
i standardowych Future. Scanner rozpoczyna i kończy skan oraz przekazuje
kolejne obserwacje. Link reprezentuje połączenie z jednym kontrolerem.
Udostępnia identyfikator systemowy, łączenie, odkrywanie GATT, zapis,
subskrypcję, odczyt powiadomień i rozłączenie. [Typy GATT](../src/model/gatt.rs)
są wspólne dla protokołu i transportu. Usługa posiada własną listę
charakterystyk, więc wynik odkrywania można zachować po powrocie z metody.

[Symulator](../tests/support/mock.rs) jest częścią testów integracyjnych.
Aplikacja nie kompiluje go do swojego pliku wykonywalnego. Funkcja Tokio
`test-util` jest włączona tylko dla testów. Nie trzeba uruchamiać GUI,
BlueZ ani urządzenia Bluetooth.

## Przygotowanie scenariusza

1. Utwórz wspólny Trace wewnątrz testu Tokio z `start_paused = true`.
2. Przekaż MockScanner listę par (czas od startu, wynik obserwacji).
   Symulator zachowuje kolejność wpisów o tym samym czasie. Powtórzenie
   identyfikatora pozwala przekazać późniejszą nazwę z odpowiedzi skanowania.
   Koniec listy daje Ok(None). Błąd skanu można wstawić zamiast obserwacji.
3. Dla każdej pary adapter i identyfikator systemowy utwórz osobny MockLink
   z układem GATT oraz listą Step(faza, czas trwania, wynik). Wywołania
   muszą odpowiadać kolejnym krokom. Zapis wymaga połączenia, właściwej
   usługi, charakterystyki i prawa do wybranego trybu. Subskrypcja wymaga
   właściwości notify. Powiadomienia podawaj w kolejności czasów liczonych
   od pomyślnej subskrypcji.
4. Sprawdź zużycie scenariusza przez assert_finished i porównaj snapshot
   ze spodziewanym śladem. Blokada dziennika obejmuje wyłącznie dostęp
   do rekordów. Podczas oczekiwania na wynik operacji pozostaje zwolniona.

Zegar Tokio przesuwa czas wirtualny do kolejnego terminu, gdy nie ma
gotowych zadań. Test może też użyć advance. Timeout w tym scenariuszu jest
wynikiem zaprogramowanym przez test. Symulator nie ustala terminów aplikacji,
nie ponawia operacji i nie prowadzi kolejek poleceń użytkownika.

## Odbiór dwóch kontrolerów

[Test](../tests/transport.rs) odtwarza dwukrotnie tę samą sekwencję.
Oba kontrolery mają nazwę MELK-OA21 A1 i różne identyfikatory.
Przy takim samym czasie startu kolejność wywołań ustala test przez
`tokio::join!(biased; ...)`. Każdy z 21 rekordów jest porównywany
z oczekiwanym zdarzeniem, czasem i identyfikatorem. Zapis zawiera oba
UUID, tryb i kopię wszystkich bajtów.

| Czas od początku próby | Zdarzenie |
|---:|---|
| 0–4 ms | Start skanu, A bez nazwy, B z nazwą, uzupełnienie nazwy A, stop skanu |
| 4 ms | Początek obu połączeń |
| 5–7 ms | Zakończenie połączeń i rozpoczęcie odkrywania GATT. B kończy odkrywanie |
| 7 ms | B rozpoczyna zapis OFF z odpowiedzią |
| 9 ms | A kończy odkrywanie i rozpoczyna zapis ON bez odpowiedzi |
| 13–14 ms | Sukces zapisu A i rozłączenie A |
| 60 007 ms | B zwraca zaprogramowany Timeout(Write) i rozpoczyna rozłączanie |
| 60 008 ms | Koniec rozłączenia B |

Dwa powtórzenia zajmują 120 016 ms czasu wirtualnego. Aby obejrzeć
ślad pierwszego powtórzenia i wykonać pozostałe testy, po pobraniu
zależności uruchom w katalogu projektu poniższe polecenie.

```sh
cargo test --frozen --test transport -- --nocapture --test-threads=1
```

Dodatkowe przypadki sprawdzają brak adaptera, odmowę dostępu, błąd odkrywania,
utratę połączenia, odrzucanie niepoprawnego celu i trybu zapisu oraz
powiadomienia na osobnej, syntetycznej charakterystyce. Próba nie potwierdza
zachowania sprzętu ani systemowego stosu Bluetooth.
