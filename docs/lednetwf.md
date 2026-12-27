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

**Hardware report.** A user reported that 0.4.2 debug2 resolved the issue on
one Mini RGB controller. The 0.4.3 candidate uses the same compact power
and RGB frames only for product ID `0x0033`. Effects and other products
retain their original formats. To check the candidate, record the visible
response to power, red, green, blue and an effect before and after reconnecting.
Keep GATT results separate and remove addresses and personal names from logs.

## Polski

Prefiks `LEDnetWF` oznacza usługę `FFFF`, zapis do `FF01` i opcjonalne
powiadomienia z `FF02`. Starsze `LEDnet` korzystają z Magic Home
(`FFE5/FFE9`). Zgodna nazwa, udany zapis ani samo powiadomienie nie
potwierdzają reakcji światła.

Dla `LEDnetWF010033…` (Mini RGB, produkt `0x33`) aplikacja oferuje
zasilanie, RGB i katalog 20 efektów SIMPLE. Brak osobnej regulacji jasności,
szybkości, bieli, CT, mikrofonu i scen sprzętowych. Profile RGBW i RGBCW
udostępniają biel, a RGBCW także CT. To możliwości oprogramowania.

**Wynik próby sprzętowej.** Użytkownik zgłosił, że 0.4.2 debug2 rozwiązał
problem na jednym kontrolerze Mini RGB. Kandydat 0.4.3 stosuje te same
krótkie ramki zasilania i RGB wyłącznie dla produktu `0x0033`. Format
efektów i poleceń dla innych modeli pozostał bez zmian. W próbie kandydata
sprawdź widoczną reakcję na zasilanie, czerwony, zielony, niebieski i efekt
przed ponownym połączeniem i po nim. Zapisz wyniki GATT oddzielnie.
Usuń z logów adresy i nazwy własne.
