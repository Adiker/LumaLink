# LumaLink · Dokumentacja / Documentation

[README po polsku](../README.pl.md) · [English README](../README.md) · [Wydania / Releases](https://github.com/Adiker/LumaLink/releases)

**English** · [Switch to English](quickstart.en.md#switch-to-english) · [Installation](../README.md#installation) · [User guide](quickstart.en.md) · [Troubleshooting](quickstart.en.md#troubleshooting) · [Build requirements](quickstart.en.md#build-requirements)

The detailed guides and engineering reports below are in Polish.

## Obsługa aplikacji

| Chcę… | Gdzie zajrzeć |
|---|---|
| Zmienić motyw | [Systemowy, jasny, ciemny i OLED](configuration.md#motyw) |
| Zmienić język interfejsu | [Polski i angielski](configuration.md#język-interfejsu) |
| Zainstalować lub zaktualizować program | [Pakiety dla Linuksa i Windows](packaging.md) · [Wybór wariantu AUR](packaging.md#trzy-warianty-aur) |
| Połączyć pierwszą taśmę | [Pierwsze uruchomienie](quickstart.md) · [Problemy z połączeniem](quickstart.md#gdy-urządzenie-nie-odpowiada) |
| Sprawdzić model kontrolera | [Ograniczenia LEDnetWF · PL/EN](lednetwf.md) · [Govee BLE · PL/EN](govee.md) · [Rozpoznawane nazwy](fff0-identification.md#rozpoznawanie) · [Wyniki prób na sprzęcie](f6.md) |
| Ustawić kolor, biel, efekt lub mikrofon | [Panel sterowania i funkcje poszczególnych modeli](panel.md) |
| Zapamiętać urządzenie lub zmienić adapter | [Nazwy, ponowne powiązanie i plik konfiguracji](configuration.md) |
| Wysłać jedno polecenie do kilku taśm | [Wybór urządzeń i grupy](groups.md) |
| Zapisać inne ustawienia dla każdej taśmy | [Sceny lokalne, uruchamianie i ponawianie](scenes.md) |

## Budowanie i rozwój

| Temat | Dokumenty |
|---|---|
| Środowisko, testy i CI | [Budowanie](building.md) · [Porównanie rendererów](renderers.md) |
| Od interfejsu do urządzenia | [Slint i Tokio](control.md) · [Model domenowy](model.md) · [Sesje i kolejki](sessions.md) |
| Bluetooth LE | [BlueZ, WinRT i narzędzie ble_probe](ble.md) · [Symulator transportu](transport.md) |
| Protokół FFF0 | [Identyfikacja i GATT](fff0-identification.md) · [Kodowanie poleceń](fff0-encoding.md) · [Wektory testowe](fff0-vectors.md) |

## Testy i wydania

| Temat | Dokumenty |
|---|---|
| Próby sprzętowe F6 | [Zestawienie](f6.md) · [Raport z Linuksa](f6-linux.md) · [Procedura dla Windows](f6-windows.md) |
| Pamięć, CPU i czas startu | [Budżety i wyniki](budgets.md) · [Metoda pomiarów](budgets/method.md) |
| Wydawanie aplikacji | [Historia zmian](../CHANGELOG.md) · [Artefakty i budowa pakietów](packaging.md#przygotowanie-pakietów) · [Weryfikacja wydania próbnego](release.md) |
| Licencje | [GPL-3.0-only](../COPYING) · [Noty autorów](../THIRD_PARTY_NOTICES.md) · [Audyt zależności](licensing.md) |
