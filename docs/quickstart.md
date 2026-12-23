# Pierwsze uruchomienie LumaLink

1. Wybierz [pakiet i instrukcję instalacji](packaging.md). Włącz Bluetooth
   i zasilanie kontrolera. Na Linuksie sprawdź, czy działa BlueZ
   (`systemctl is-active bluetooth`, `bluetoothctl show`). Windows wymaga
   obsługi BLE i bibliotek uruchomieniowych Visual C++ x64.
2. Rozłącz aplikację telefonu. W LumaLink kliknij **Szukaj**, odczekaj
   10 sekund i wybierz własny MELK. Porównaj identyfikator, zwłaszcza gdy
   kilka taśm ma taką samą nazwę. Dopisek „pamięć systemu” nie potwierdza
   obecności urządzenia. Kliknij **Połącz**. Samo połączenie nie zmienia światła.
3. Po uzyskaniu gotowości kliknij **Włącz**, ustaw RGB i wybierz **Wyślij kolor**.
   Jasność wyślij osobno. „Wysłano” potwierdza zakończenie zapisu przez
   transport. Stan światła sprawdź wzrokowo. **Rozłącz** kończy sesję.
4. Aby sterować kilkoma urządzeniami, po skanie otwórz **Grupy**,
   zaznacz cele, nadaj nazwę i wybierz **Zapisz nową**. Połącz zaznaczone
   urządzenia. Panel pokazuje [wspólne możliwości](groups.md).
   Po błędzie sprawdź status każdego celu.
5. Otwórz **Sceny → Nowa → Dodaj wybór**. Nazwij scenę, dla każdego celu
   wybierz **Edytuj**, ustaw wartości i kliknij **Zastosuj do celu**.
   **Zapisz** zachowuje ustawienia lokalnie. **Uruchom zapisaną** zmienia
   światło. Po przerwaniu sprawdź [wyniki i zasady ponawiania](scenes.md).

## Gdy urządzenie nie odpowiada

| Objaw | Co sprawdzić |
|---|---|
| Brak adaptera | Sprawdź zasilanie radia i uprawnienia systemowe. Zamknij inne programy BLE. |
| Brak wyniku | Przybliż adapter do taśmy, odsuń od przewodów USB 3, rozłącz telefon i powtórz skan. |
| Zapisana taśma wymaga powiązania | Porównaj fizyczne urządzenie i wykonaj [ponowne powiązanie](configuration.md). |
| Niezgodny profil | Wymagana jest zapisywalna FFF3 w FFF0. Podobna nazwa nie gwarantuje zgodności. |
| Timeout lub zerwanie | Sprawdź zasilanie, ponów skan i połączenie. Sprawdź światło przed ponowieniem polecenia. |
| Brak efektu w grupie | Wybierz urządzenia jednej rodziny. MELK i Lotus mają różne katalogi. |
| AppImage bez FUSE | Uruchom plik z opcją `--appimage-extract-and-run`. |

W **Diagnostyce** sprawdź etap, na którym wystąpił błąd. Przed przekazaniem
logu usuń identyfikatory urządzeń. **Licencje i kod źródłowy** pokazują
licencje oraz odnośnik do rewizji. Aby pobrać cały zestaw offline,
w odpowiadającym przebiegu GitHub Actions **Packages** wybierz artefakt
**source**, rozpakuj ZIP i sprawdź `sha256sum -c SHA256SUMS`. Dla AppImage
pobierz też artefakt **appimage** z dodatkowymi źródłami runtime.
