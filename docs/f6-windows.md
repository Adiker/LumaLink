# F6 · Windows / WinRT

**Nie sprawdzono.** W trakcie odbioru wersji `397d043` nie było dostępu do
Windows z fizycznym radiem BLE i taśmą. Wersja systemu, adapter, sterownik,
firmware kontrolera, właściwości FFF3, tryb zapisu i reakcja światła pozostają
nieustalone. Wyniki kompilacji, CI i prób pod Wine nie wypełniają pól WinRT
w [macierzy F6](f6.md).

## Powtórzenie na Windows

1. Zanotuj kompilację z `winver`, model i wersję sterownika radia z Menedżera
   urządzeń, model taśmy i znaną wersję firmware. Zamknij inne połączenia BLE
   z taśmą. Uruchom natywnie `cargo run --locked --release`.
2. Wykonaj [sekwencję F6](f6.md#przebieg). Zapisz osobno właściwości
   charakterystyki, rodzaj zapisu WinRT, wynik operacji i obserwację taśmy.
   Zanotuj także ewentualny błąd dostępu do radia.
3. Po odcięciu zasilania kontrolera sprawdź zachowanie aktywnej sesji
   i ponowne wykrycie. Osobno uśpij Windows z otwartą aplikacją i po wznowieniu
   sprawdź stan sesji, możliwość sterowania i brak odtworzenia zaległych poleceń.
   Zapisz, czy wymagane było ręczne połączenie lub restart aplikacji.
4. Uzupełnij kolumnę Windows tylko dla obserwowanych funkcji danego modelu.
   Pomiń adresy Bluetooth i identyfikatory systemowe w publicznym raporcie.
