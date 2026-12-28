# Govee BLE · experimental / eksperymentalny

## Polski

LumaLink obsługuje eksperymentalnie kontrolery i taśmy **Govee BLE**
(prefiksy nazw Bluetooth `Govee_H`, `ihoment_H`, `GBK_H`) przez charakterystykę
zapisu `00010203-0405-0607-0809-0a0b0c0d2b11` w usłudze
`00010203-0405-0607-0809-0a0b0c0d1910` (opcjonalne powiadomienia `...2b10`).

| Profil | Rozpoznawane modele | Zasilanie | Jasność | Kolor RGB | Odczyt stanu (`0xAA`) |
|---|---|---|---|---|---|
| `govee_rgb` | Standardowe RGB (`H6159`, `H6104`, `H6110`, `H6141`, `H6008` i inne) | tak (`33 01`) | 0–100% (`0..255`) | tak (`33 05 02`) | opcjonalny (`2b10`) |
| `govee_rgbic` | Segmentowane RGBIC (`H617A`–`H617E`, `H618A`–`H618F`, `H619A`–`H619Z`, `H61A0`–`H61F2`) | tak (`33 01`) | 0–100% (`0..100`) | tak (`33 05 15 01`) | opcjonalny (`2b10`) |

Wszystkie polecenia używają stałych, 20-bajtowych ramek z sumą kontrolną XOR
(zero alokacji sterty). Po połączeniu LumaLink nie wysyła spekulatywnych
zapisów — słucha pasywnie na powiadomienia `0xAA` i udostępnia przycisk
**Odczytaj stan** (`lumalink ctl query`) do odpytania stanu na żądanie.

Obsługa Govee BLE wymaga prób sprzętowych F6. Jeśli Twój model używa innego
wariantu ramki koloru lub jasności, uruchom narzędzie diagnostyczne:

```sh
cargo run --locked --example ble_probe -- --dump "Govee_H6159_XXXX"
```

## English

LumaLink provides experimental support for **Govee BLE** lights
(`Govee_H*`, `ihoment_H*`, `GBK_H*`) via GATT service
`00010203-0405-0607-0809-0a0b0c0d1910` and write characteristic
`00010203-0405-0607-0809-0a0b0c0d2b11` (optional notify `...2b10`).

- **`govee_rgb`:** classic RGB models using `33 05 02` colour frames and `0..255` brightness.
- **`govee_rgbic`:** segmented RGBIC strips (`H617A`–`H61F2` series) using `33 05 15 01 ... FF 7F` all-segment colour frames and `0..100` brightness.
- **Readback:** listens passively to 20-byte XOR-verified `0xAA` notifications on `...2b10` with zero speculative writes on connect, and supports on-demand **Read state** / `lumalink ctl query` (`AA 01`).

Hardware verification (F6) is still pending. To collect an anonymized GATT layout dump without writing to the device:

```sh
cargo run --locked --example ble_probe -- --dump "Govee_H6159_XXXX" --json
```
