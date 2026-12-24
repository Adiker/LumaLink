# Grupy urządzeń

[Dokumentacja](README.md) · [Pierwsze kroki](quickstart.md)

## Wybór i zapis

1. Wybierz **Szukaj**, a następnie **Grupy**. Sprawdź identyfikatory przy
   nazwach. Dwa urządzenia o tej samej nazwie mogą działać niezależnie.
2. Kliknięcie nazwy wybiera jeden wiersz. Pole wyboru lub Ctrl z kliknięciem
   zmienia zaznaczenie wiersza. Shift zaznacza zakres, Ctrl z Shift dodaje zakres.
3. Aby zapamiętać wybór, wpisz unikalną nazwę (1–64 znaki) i kliknij
   **Zapisz nową**. Program zapamięta też nowe urządzenia.
   **Zastąp wybraną** zmienia skład i nazwę. Usunięcie grupy wymaga
   potwierdzenia i zachowuje urządzenia.
4. **Wybierz** zastępuje zaznaczenie, **Dodaj do wyboru** łączy je z grupą.
   Przykładowo grupy A+B oraz B+C dają A, B, C w tej kolejności.
   [Konfiguracja](configuration.md) przechowuje płaską listę wyjść urządzeń.
   Ponowne powiązanie zachowuje członkostwo dzięki stałemu identyfikatorowi.
5. Połącz wybrane urządzenia. Podczas pracy można zawęzić wybór i ponownie
   go rozszerzyć w obrębie bieżącej sesji. Aby dołączyć inne urządzenia,
   rozłącz zestaw i wybierz nowy skład. Edycja grup jest dostępna po rozłączeniu.

## Sterowanie

Panel pokazuje wspólne możliwości. Dla MELK i Lotus nie ma wspólnego
katalogu efektów ani EQ. Aby uruchomić efekt, zaznacz urządzenia jednej
rodziny. Przed wysyłką program sprawdza polecenie dla całego wyboru,
w tym rodzinę i rodzaj efektu. Sam numer nie identyfikuje efektu.

Każdy kontroler ma osobną sesję i kolejkę. Można sterować gotowymi
urządzeniami, gdy pozostałe jeszcze się łączą. Termin polecenia wynosi
6 sekund dla gotowego celu i 15 sekund dla łączącego się celu.
W trakcie pracy zestawu nowe polecenie może zainicjować jedną próbę
ponownego połączenia po przejściowym błędzie. Ręczne rozłączenie
kończy sesję. Brak wyniku skanu lub niezgodność profilu wymaga
ponownego skanu lub sprawdzenia powiązania. Program nie odtwarza poleceń.

Wyniki są widoczne przy urządzeniach. Komunikat o różnych lub nieznanych
wartościach porównuje ostatnie udane zapisy danego parametru w sesji.
Kontrolery mogą wykonać polecenia w różnym czasie. Udany zapis GATT
nie potwierdza fizycznego stanu światła.

## Weryfikacja

Dla każdego renderera uruchom w katalogu projektu poniższe testy na Linuksie.

```sh
for renderer in software femtovg; do
  cargo test --locked --no-default-features --features "$renderer" --bin lumalink
  xvfb-run -a cargo test --locked --no-default-features --features "$renderer" --bin lumalink -- --ignored
done
```

Testy korzystają z tymczasowej konfiguracji i symulacji BLE.
Sprawdzają nakładanie się grup, migrację, zmianę powiązania, wybór w Slint,
niezależność kolejek przy opóźnieniu, niedostępny cel i odrzucenie efektu
135 z obu katalogów w mieszanym zestawie.
