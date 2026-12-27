# Zengge LEDnetWF · experimental / eksperymentalny

## English

The `LEDnetWF` prefix selects service `FFFF`, write characteristic `FF01`
and optional notifications on `FF02`. Older `LEDnet` devices use Magic Home
(`FFE5/FFE9`). A matching name, a successful write or a notification alone
cannot establish that the light followed a command.

For `LEDnetWF010033…` (Mini RGB, product `0x33`), the app offers power,
RGB and 20 SIMPLE catalogue entries. There is no separate brightness,
speed, white, CT, microphone or hardware scene control. RGBW and RGBCW
profiles expose white and, for RGBCW, CT. These are software capabilities.

**Pending hardware check.** The separate 0.4.2 debug2 build uses a different
power and RGB format for Mini RGB. The 0.4.3 candidate retains the original
format. For each build record the product ID, visible response to on/off,
red, green, blue and an effect, then repeat after reconnecting. Record
GATT results separately. Remove addresses and personal names from logs.
Do not infer compatibility with other variants from a single unit.

## Polski

Prefiks `LEDnetWF` oznacza usługę `FFFF`, zapis do `FF01` i opcjonalne
powiadomienia z `FF02`. Starsze `LEDnet` korzystają z Magic Home
(`FFE5/FFE9`). Zgodna nazwa, udany zapis ani samo powiadomienie nie
potwierdzają reakcji światła.

Dla `LEDnetWF010033…` (Mini RGB, produkt `0x33`) aplikacja oferuje
zasilanie, RGB i katalog 20 efektów SIMPLE. Brak osobnej regulacji jasności,
szybkości, bieli, CT, mikrofonu i scen sprzętowych. Profile RGBW i RGBCW
udostępniają biel, a RGBCW także CT. To możliwości oprogramowania.

**Do sprawdzenia na sprzęcie.** Osobna kompilacja 0.4.2 debug2 zmienia
format zasilania i RGB dla Mini RGB. Kandydat 0.4.3 zachowuje dotychczasowe
ramki. Dla obu kompilacji odnotuj ID produktu, widoczną reakcję na włączenie,
wyłączenie, czerwony, zielony, niebieski i efekt. Powtórz po połączeniu
na nowo. Zapisz wyniki GATT oddzielnie. Usuń z logów adresy i nazwy własne.
Wynik jednego egzemplarza nie potwierdza zgodności innych wariantów.
