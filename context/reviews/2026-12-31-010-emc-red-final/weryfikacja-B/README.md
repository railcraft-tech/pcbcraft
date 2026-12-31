# Weryfikacja B: 85 twierdzeń o ocenie EMC i RED

Oceniany commit: `578ff04`. Werdykty są w `werdykty.json` (Z01–Z68, P01–P17 i nowe N01), próby w `skrypty/`, ich wyniki w `wyniki/`.

## Metoda

- Własny klon i własna kompilacja. Zachowanie odtworzone przez `tests single-run --format json` na małych płytkach z `skrypty/plyta.py` oraz na 18 publicznych płytkach demonstracyjnych KiCada.
- Liczby z własnych rachunków: ngspice (ESD, udary, szczyty rezonansu), różnice skończone (przesłuch, impedancja), model wnękowy (para płaszczyzn), całkowanie detektorów i widm.
- 20 punktów nie ma w polu `metoda` uruchomienia: dotyczą opisu, wzoru albo źródła. Pełna lista jest w `wyniki/sprawdz_json.txt`.
- Częstość oceniona na płytkach demonstracyjnych. To mała próba, w której dużo jest starszych płytek dwuwarstwowych.

## Wynik

| | potwierdzony | częściowo | obalony | nierozstrzygnięty |
|---|---|---|---|---|
| Z01–Z68 | 54 | 14 | 0 | 0 |
| P01–P17 | 14 | 3 | 0 | 0 |
| N | 1 | | | |

`potwierdzony` znaczy, że opis zachowania jest prawdziwy, a nie, że sprawa jest ważna: 40 zarzutów ma wagę `niska`, 3 mają `brak`.

### Waga wysoka

1. **Z26**: przyrostek napięcia w nazwie robi z sygnału zasilanie. `SPI_CLK_3V3` znika z trzech reguł, a na jednej płytce demonstracyjnej 60 z 69 zgłoszeń `decoupling` jest fałszywych.
2. **Z24**: przy przejściu masa–zasilanie reguła żąda przelotki masy, która nie pomaga, a nie uznaje kondensatora. Przeczy to wiedzy samego narzędzia (`routing.md`).
3. **Z33**: opóźnienie pary to suma całej miedzi sieci, więc podwójne pola USB-C dają fałszywe `failed`.
4. **Z20**: na dwóch warstwach zegar nad przeciętą masą przechodzi bez uwagi. Dokumentacja to zastrzega, wynik nie.

### Nowe

- **N01** (średnia): pola wylewek różnych sieci na jednej warstwie są sumowane. Masa na 13 % i +3V3 na 13 % płytki dają „płaszczyznę”, a `return-path` i `stackup` zmieniają się z `failed` na `passed`.

### Od czego zacząć poprawki

Z26, Z28 i Z27 mają wspólną przyczynę (rozpoznawanie sieci po nazwie). Z24, Z25, Z41 i N01 mają wspólną przyczynę (warstwa jest płaszczyzną albo nie, bez pytania o sieć i miejsce). Z61 (napisać, ile obiektów reguła obejrzała) kosztuje najmniej i odsłania resztę przeoczeń.

## Czego nie sprawdzono

- Z48: tabel poziomów dla portu DC i portu sygnałowego (IEC 61000-6-1 i 61000-6-2) nie udało się otworzyć. Ta część zarzutu nie jest potwierdzona.
- Teksty płatne: IEC 61000-4-2, 61000-4-4, 61000-4-7. Nie cytuję ich treści.
- Nie dały się pobrać: ST AN316 (tylko fragment z wyszukiwarki), ST AN5612, ST TN1517, ADI AN-333 i AN-136, ITU-T K.91, ITU-R BS.1698. Nie otwierałem Keysight AN 150 ani opisu filtrów Rohde & Schwarz.
- Rachunki ESD (Z12, Z13) zależą od modelu układu (1, 3 i 5 Ω) i nie zawierają nasycenia koralika. Kierunek wniosku nie zależy od tego założenia, liczby tak.
- Odsetek w Z07 (19,5 %) policzono dla 18 płytek i własnych kryteriów pary, więc nie jest wprost porównywalny z 14,5 % z listy.

## Otwarte źródła

- ETSI: EN 300 328 V2.2.2, EN 301 489-1 V2.2.3.
- UE: wykaz norm RED z 18.12.2026, decyzja (UE) 2026/2003 (BOE), wykaz norm EMC z 19.9.2022, zalecenie 1999/519/WE (https://www.boe.es/doue/1999/199/L00059-00070.pdf).
- USA: 47 CFR 15.107 (law.cornell.edu), FCC OET Bulletin 65 (https://transition.fcc.gov/Bureaus/Engineering_Technology/Documents/bulletins/oet65/oet65.pdf).
- IEC: publiczna kopia FDIS 61000-4-5:2014; fragmenty podglądowe 61000-6-1:2005 i 2016, 61000-6-2:2016, prEN IEC 61000-4-29:2026.
- USB 2.0 Electrical Compliance Specification v1.08.
- Texas Instruments (www.ti.com/lit): SLAA530B, SCAA082A, SLLA414A, SPRACP4A, SLAAE45, SBAA548A, karta TPS54331; HDMI Design Guide (e2e.ti.com, plik 4812).
- JLCPCB: https://jlcpcb.com/blog/via-stitching-in-pcb-design. LearnEMC: pytanie z 29.09.2025 (learnemc.com/qotw-250929), tylko przez wynik wyszukiwania.

## Niezależność

Katalogiem startowym sesji był katalog innego przeglądu (`…-009-…`); żadnego pliku w nim nie otwierałem. W kontekście sesji były nazwy katalogów przeglądów, tytuły pięciu ostatnich commitów i spis pamięci projektu, bez ustaleń o tych punktach.

## Uwaga do prób

- `wyniki/reguly_a.txt`, wiersz `z23_niedotyka_08`: próba wadliwa, zastąpiona przez `powrot_Z23_Z41.py`.
- Skrypty oczekują klonu i programu w `/dev/shm/emcver-b` (katalog usunięty po pracy) albo ścieżki programu w zmiennej `PCBCRAFT`.
