# Pierwsze uruchomienie LumaLink

[README po polsku](../README.pl.md) · [English](quickstart.en.md) · [Dokumentacja](README.md)

## Zmień język

Na górnym pasku obok motywu wybierz **Polski** lub **English**. Język
zmienia się od razu, także podczas połączenia. LumaLink zapamięta wybór,
o ile konfiguracja pozwala na zapis. Wcześniejsze zdarzenia zachowają
oryginalne brzmienie. Jeśli nie widzisz listy języków, [zaktualizuj aplikację](packaging.md) do wersji 0.2.0 lub nowszej.

## Wybierz motyw

Na prawo od języka wybierz **Systemowy**, **Jasny**, **Ciemny** lub **OLED**.
[Motyw OLED](configuration.md#motyw) ma czarne tło i ciemne kontrolki.
Zmiana motywu nie wpływa na kolor ani jasność taśmy.

## Połącz taśmę

1. Wybierz [pakiet i instrukcję instalacji](packaging.md). Włącz Bluetooth
   i zasilanie kontrolera. Na Linuksie sprawdź, czy działa BlueZ
   (`systemctl is-active bluetooth`, `bluetoothctl show`). Windows wymaga
   obsługi BLE i bibliotek uruchomieniowych Visual C++ x64.
2. Rozłącz aplikację telefonu. W LumaLink kliknij **Szukaj**, odczekaj
   10 sekund i wybierz swój kontroler. Porównaj identyfikator, zwłaszcza gdy
   kilka taśm ma taką samą nazwę. Dopisek „pamięć systemu” nie potwierdza
   obecności urządzenia. Kliknij **Połącz**. Samo połączenie nie zmienia światła.
3. Po uzyskaniu gotowości kliknij **Włącz**, wpisz np. `#FF7020`
   i wybierz **Wyślij kolor**.
   Użyj **Wyślij jasność**, aby zmienić jasność.
   „Wysłano” oznacza, że zapis Bluetooth się zakończył. Sprawdź efekt na taśmie.
   **Rozłącz** kończy sesję.

## Zapamiętaj urządzenie

Po skanie wybierz kontroler i otwórz **Zapisane**. Wpisz nazwę, kliknij
**Zapamiętaj jako nowe** i poczekaj na komunikat **Zapisano**. Po ponownym
uruchomieniu programu ręcznie rozpocznij skan i połączenie. Po zmianie
adaptera sprawdź, [jak ponownie powiązać urządzenie](configuration.md).

## Grupy i sceny

1. Aby sterować kilkoma urządzeniami, po skanie otwórz **Grupy**,
   zaznacz cele, nadaj nazwę i wybierz **Zapisz nową**. Połącz zaznaczone
   urządzenia. Panel pokazuje [wspólne możliwości](groups.md).
   Po błędzie sprawdź status każdego celu.
2. Po zapisaniu urządzeń otwórz **Sceny → Nowa → Dodaj wybór**. Nazwij scenę, dla każdego celu
   wybierz **Edytuj**, ustaw wartości i kliknij **Zastosuj do celu**.
   **Zapisz** zachowuje ustawienia lokalnie. **Uruchom zapisaną** zmienia
   światło. Po przerwaniu sprawdź [wyniki i zasady ponawiania](scenes.md).

## Gdy urządzenie nie odpowiada

| Objaw | Co sprawdzić |
|---|---|
| Brak adaptera | Sprawdź zasilanie radia i uprawnienia systemowe. Zamknij inne programy BLE. |
| Brak wyniku | Przybliż adapter do taśmy, odsuń od przewodów USB 3, rozłącz telefon i powtórz skan. |
| Zapisana taśma wymaga powiązania | Porównaj fizyczne urządzenie i wykonaj [ponowne powiązanie](configuration.md). |
| Niezgodny profil | Sprawdź parę usługi i zapisywalnej charakterystyki w [tabeli profili](../README.pl.md). Podobna nazwa nie gwarantuje zgodności. |
| Timeout lub zerwanie | Sprawdź zasilanie, ponów skan i połączenie. Sprawdź światło przed ponowieniem polecenia. |
| Brak efektu w grupie | Wybierz urządzenia jednej rodziny. MELK i Lotus mają różne katalogi. |
| AppImage bez FUSE | Uruchom plik z opcją `--appimage-extract-and-run`. |

## Zgłaszanie problemów i pobieranie źródeł

W **Diagnostyce** sprawdź etap, na którym wystąpił błąd. Przed [zgłoszeniem problemu](https://github.com/Adiker/LumaLink/issues)
usuń z logu nazwy i identyfikatory urządzeń.

**Licencje i kod źródłowy** pokazują
licencje oraz odnośnik do rewizji. Z [wydania](https://github.com/Adiker/LumaLink/releases)
pobierz archiwum `lumalink-<wersja>.tar.gz` z zależnościami oraz `SHA256SUMS`.
Sprawdź sumę archiwum przed rozpakowaniem. Dla AppImage dostępne są też
źródła środowiska uruchomieniowego w pliku z końcówką `-appimage-runtime-sources.tar.gz`.
[Instrukcja budowania](building.md) opisuje wymagane narzędzia.

## Sterowanie kółkiem

Kółko zmienia suwak o 5 jednostek, EQ o 1, a listę o jedną pozycję.
**Wysyłaj na żywo** obejmuje efekty, sceny sprzętowe i suwaki mikrofonu.
Mikrofon włączasz i wyłączasz przyciskami. Wyłącz tryb na żywo przed
przeglądaniem efektów bez wysyłania. [Ograniczenia LEDnetWF](lednetwf.md).
