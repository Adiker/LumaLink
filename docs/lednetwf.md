# Zengge LEDnetWF · experimental / eksperymentalny

## Polski

W zakładce **Efekty** wybierz efekt i szybkość. 0% oznacza najwolniejsze
tempo, 100% najszybsze. Kontroler rozróżnia 31 poziomów. Zmiana szybkości
lub jasności ponownie uruchamia efekt wybrany na liście. Wysyłanie na żywo
łączy szybkie zmiany. Po jego wyłączeniu użyj przycisku wysyłania.

| Produkty SIMPLE (ID szesnastkowe) | Dostępne funkcje |
| --- | --- |
| Wszystkie profile SIMPLE | Zasilanie, RGB, 20 efektów (ID 37–56), szybkość 0–100% |
| 08, 33, 3C, 54, 5B | Jasność efektu 1–100% w tej samej ramce |
| 08, 3C, 54, 5B | Bursztynowa świeca o trzech amplitudach migotania (ID 101–103) |
| 08, 3C | Niezależne polecenie jasności 0–100% |
| 08, 3C, 48 | Mikrofon kontrolera. Ustaw czułość 1–100% i kliknij włączenie mikrofonu, aby zastosować wartość |
| 04, 06, 20, 26, 27, 44, 48, 54 | Biel |
| 07, 0E, 1E, 25, 29, 35, 3B | Biel i mieszanie ciepłej z zimną |

Dla Mini RGB `0x33` jasność dotyczy efektu. W scenie lokalnej użyj pól
jasności i szybkości w trybie efektu. Puste pola oznaczają odpowiednio
100% i 50%. Starsze wersje aplikacji mogą odrzucić konfigurację po
zapisaniu sceny z nowym polem jasności efektu. Przed takim testem
wyeksportuj konfigurację. Grupa udostępnia tylko wspólne ustawienia.

## English

In **Effects**, select an effect and set its speed. 0% is slowest, 100%
fastest, with 31 distinct steps. Adjusting speed or effect brightness
reissues the selected effect. Use the send buttons when live control is off.
The controller receives a single frame with the selected values.

All SIMPLE profiles offer power, RGB and 20 effects (IDs 37–56). Products
08, 33, 3C, 54 and 5B support effect brightness (1–100%). Except for 33,
these also offer three amber candle presets (IDs 101–103). Products 08
and 3C support independent brightness. On 08, 3C and 48 choose sensitivity
(1–100%) and press Enable microphone to apply it. RGBW adds white and
RGBCW adds white mixing. Product IDs are hexadecimal.

For local LEDnetWF effects the brightness and speed fields default to
100% and 50%. Export settings before saving a scene with effect brightness,
as older versions may reject the new field. Groups expose shared controls.

## CLI

```sh
lumalink ctl effect 37 --speed 80 --brightness 45 --device "Mini RGB"
lumalink ctl effect 37 --speed 20 --device "RGBW"
```

## BLE

`LEDnetWF` uses FFFF / FF01 with optional notifications on FF02.
Older `LEDnet` uses Magic Home (FFE5 / FFE9, optional notify FFE0 / FFE4).
Unknown names retain the generic RGB fallback. Symphony and IOTBT require
separate protocols.

When `FF02` notifies are available, LumaLink listens passively for status
frames (`0x81`) without performing speculative writes on connect. You can
also click **Read state** (**Odczytaj stan**) to send the read-only query
frame (`81 8A 8B 96`) on demand, and **Apply to editor** (**Wczytaj do
edytora**) to load the reported colour/mode into the sliders. Reported
power state is also used by `lumalink ctl toggle` and `lumalink ctl status --json`.

Mini RGB (0033) retains the compact power and RGB commands reported
working in debug2. A GATT write does not confirm the visible result.
Compare slow and fast cross-fades, repeat after reconnecting and check
power and RGB separately. Remove identifiers from shared logs.

Protocol references / Źródła
[profile produktów](https://github.com/8none1/lednetwf_ble/blob/main/custom_components/lednetwf_ble/const.py)
· [formaty poleceń](https://github.com/8none1/lednetwf_ble/blob/main/custom_components/lednetwf_ble/protocol.py).
