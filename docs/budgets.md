# Etap 16 · Budżety wydajności

**Linux, Slint Software, release, 20 grudnia 2026. Cel pamięci w spoczynku
pozostaje niezrealizowany.** Aplikacja mieści się w 40 MiB przy 100% na obu
serwerach i przy 150% na X11. Przy 150% na Waylandzie i 200% na obu serwerach
każda próba I0 i I1 przekracza próg. Średnie użycie CPU w spoczynku spełnia
cel poniżej 0,5% jednego rdzenia. Wszystkie próby U spełniają cel poniżej 60 MiB.
Zimny start i Windows pozostają niezmierzone zgodnie z ustaleniami.

## Widoczne okno

Mediana z pięciu osobnych P95 RSS w MiB. I oznacza spoczynek, U pracę,
cyfra liczbę celów symulatora. Ostatnia kolumna podaje największą średnią CPU
z prób I, w procentach jednego rdzenia.

| Serwer | Skala | I0 | I1 | U1 | I2 | U2 | I4 | U4 | I8 | U8 | CPU I |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| X11 | 100% | 32,48 | 33,86 | 35,89 | 33,76 | 36,08 | 33,84 | 35,40 | 32,31 | 35,18 | 0,0067 |
| X11 | 150% | 36,99 | 37,29 | 39,39 | 37,08 | 39,32 | 37,11 | 39,52 | 37,43 | 40,01 | 0,0067 |
| X11 | 200% | 44,25 | 43,74 | 45,82 | 43,81 | 45,82 | 43,59 | 46,05 | 44,01 | 46,24 | 0,0067 |
| Wayland | 100% | 35,01 | 36,40 | 38,34 | 36,26 | 38,17 | 36,39 | 37,29 | 34,93 | 37,39 | 0,0067 |
| Wayland | 150% | 43,97 | 44,34 | 46,54 | 44,37 | 46,59 | 44,55 | 46,45 | 44,25 | 47,04 | 0,0033 |
| Wayland | 200% | 56,89 | 57,25 | 59,22 | 56,98 | 59,30 | 57,37 | 59,38 | 56,96 | 59,73 | 0,0033 |

75 ze 150 prób I przekroczyło próg RAM, w tym 30 z 60 prób I0 i I1.
W 120 próbach U symulator zakończył 936 000 zapisów, po 2080 na cel i próbę.
Najwyższe P95 wyniosło 59,98438 MiB (Wayland U8, 200%). Zapas około
16 KiB jest zbyt mały, aby zakładać powtarzalność na innych komputerach.

Po minimalizacji I0 przy 100%, 150% i 200% mediana P95 wyniosła odpowiednio
33,18, 36,45 i 42,96 MiB na X11 oraz 34,86, 44,01 i 56,74 MiB na Waylandzie.

## Analiza przekroczenia

[Próba uproszczonego okna z Etapu 02](renderers.md) przy 200% dała 42,11 MiB
na X11 i 38,98 MiB na Waylandzie z dużym rozrzutem. To wcześniejsza wersja
programu. Obecne I0 przy 200% przekracza próg już bez sesji. Zmiana skali
ze 100% na 200% zwiększyła medianę I0 o 11,77 MiB na X11 i 21,88 MiB na
Waylandzie. Dodatkowy koszt obrazu 32-bitowego wynosi teoretycznie 10,99 MiB.
Wyniki są zgodne z wpływem rozmiaru buforów. Pomiar RSS nie pozwala ustalić
ich liczby. Różnice I1 względem I0 są dużo mniejsze.

Powtórzenie pięciu I0 po zmianie wyłącznie optymalizacji release na
`opt-level=s` dało 42,48 MiB na X11 przy 200% oraz 42,28 i 55,19 MiB
na Waylandzie przy 150% i 200%. Wszystkie 15 prób nadal przekraczało
40 MiB. Domyślna konfiguracja wydania i wymiary okna pozostały bez zmian.

## Fizyczna MELK-OA21 A1

X11, 100%, jeden dostępny kontroler. Pięć pełnych I1 bez zapisów dało P95
33,28–34,87 MiB. CPU nie wzrosło o pełny takt licznika w żadnym pomiarze I1.
Pięć pełnych U1 dało P95 35,54–36,96 MiB. Transport zakończył 10 400 zapisów
obciążenia oraz po pięć włączeń i wyłączeń. Kolumna writes zawiera włączenie,
wyłączenie po próbie jest zapisane w polu off. Nie weryfikowano optycznie
każdej zmiany. Próby M2/M4/M8 wykonano w symulatorze.

Łącznie odrzucono 20 prób sprzętowych. Sześć skanów nie wykryło celu,
siedem połączeń nie powiodło się, trzy zerwano w rozgrzewce, dwa I1 utraciły
sesję, jedno U1 przerwano w trakcie, a w innym U1 po ponownym połączeniu
brakowało zapisów. Wyniki ukończonych prób nie dowodzą stabilności radia.

## Błędy i praca długotrwała

Wszystkie 150 prób E zakończyło się powrotem do spoczynku bez aktywnych zadań,
pracowników ani zaległych żądań. Liczniki na próbę były takie same w każdej skali.

| Zdarzenie | Próby połączenia | Zakończone zapisy | Wybudzenia Tokio |
|---|---:|---:|---:|
| Skan bez wyników | 0 | 0 | 1 |
| Brak adaptera w symulatorze | 0 | 0 | 1 |
| Brak dostępu do portalu przez D-Bus | 0 | 0 | 1 |
| Zerwanie podczas sceny | 1 | 1 | 2 |
| Timeout połączenia | 1 | 0 | 7 |

W każdej z 30 prób D przez 30 minut wykonano 60 połączeń i 120 scen
(360 zapisów). Sprawdzono postęp po obu scenach i opróżnienie kolejek
po każdym rozłączeniu. Maksymalna obserwowana kolejka miała jeden element.
Na końcu pozostało zero zadań Tokio. Liczba wątków pozostała równa 9,
a liczba deskryptorów nie zmieniła się w żadnym procesie. Mediana RSS
ostatnich pięciu minut wzrosła względem pierwszych o 0,0625–0,1055 MiB.
To ograniczony czas obserwacji, bez gwarancji dla dłuższych sesji.

## Start

Ciepły start zwykłego wydania na X11 przy 100%. Każda seria obejmuje 30
uruchomień, bez błędów. Czasy w ms od startu procesu. Interakcja obejmuje
reakcję na kliknięcie „Zapisane”.

| Warunki | P95 pełnego widoku | Mediana interakcji | P95 interakcji | Maksimum interakcji |
|---|---:|---:|---:|---:|
| Brak konfiguracji | 94,00 | 236,60 | 254,20 | 261,17 |
| Znany plik ustawień | 100,36 | 228,93 | 260,70 | 262,29 |
| Brak systemowego D-Bus | 67,50 | 216,27 | 225,32 | 226,97 |

Dodatkowe [90 uruchomień ze znacznikami](budgets/markers.json) także
zakończyło się poprawnie. Nie wykonano 20 restartów systemu, więc cel
P95 zimnego startu poniżej 1 s pozostaje bez oceny.

## Dane i ograniczenia

[Metoda i polecenia](budgets/method.md) · [101 serii](budgets/summary.csv) ·
[Wyniki procesów](budgets/runs.csv) · [Surowe próbki](budgets/samples.json.gz) ·
[Start](budgets/warm.json) · [Wykluczenia](budgets/exclusions.json) ·
[Zachowane nieudane próby](budgets/excluded.json.gz)

Zestawienie obejmuje 505 procesów i 196 500 przedziałów sekundowych.
Archiwum zawiera ponadto 16 wcześniejszych poprawnych pojedynczych pomiarów.
Mediana czasu CPU obserwatora wyniosła 0,365 s dla prób 300 s i 2,059 s dla
prób 1800 s. W pierwszej serii zbyt wiele równoległych pulpitów doprowadziło
do wyczerpania pamięci hosta. Wykluczono 26 pomiarów z opóźnieniami
i 56 pustych plików. Odrzucono też pięć prób z błędną obsługą geometrii
i przerwaniem procesu przy minimalizacji. Powtórki działały w grupach
z limitem pamięci i wyłączonym swapem dla grupy. Pozostałe aplikacje
na komputerze oraz współbieżność procesów mogły wpływać na wyniki.
