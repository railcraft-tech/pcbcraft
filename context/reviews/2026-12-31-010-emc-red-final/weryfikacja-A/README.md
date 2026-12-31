# Weryfikacja A: 85 twierdzeń o sprawdzaniu EMC i RED

Oceniany stan: commit `578ff04`. Werdykty są w `werdykty.json` (85 punktów i jedno nowe ustalenie, N01). Składa je i sprawdza `skrypty/zbierz.py` z plików `skrypty/werdykty/*.py`.

## Metoda

- Własny klon i własna kompilacja (debug). Zachowanie odtwarzałem na małych płytkach z generatora `skrypty/plytka.py`, na publicznych płytkach demonstracyjnych KiCada oraz przez `tests single-run` i `script run`.
- Liczby policzyłem niezależnie: metoda momentów dla linii i par (numpy), linie Fouriera, model wnęki, pole krótkiego dipola, całki analityczne. Tam, gdzie wynik zależy od założenia, w polu `liczby` jest wrażliwość na nie.
- Źródła otwierałem sam. Gdy to się nie udało, jest to napisane przy punkcie i niżej.
- Sama lektura wystarczyła tylko tam, gdzie zachowanie jest z kodu oczywiste (pole `metoda`).

## Wynik

| Werdykt | Liczba (z N01) |
| --- | --- |
| potwierdzony | 71 |
| czesciowo | 14 |
| obalony | 1 |
| nierozstrzygniety | 0 |

Potwierdzenie nie oznacza zgody na każde słowo: w 34 potwierdzonych punktach pole `korekta` zawiera zastrzeżenie, które nie zmienia istoty. Gdy poprawki wymaga liczba, zakres, źródło lub wniosek, werdykt to `czesciowo`: Z03, P06, Z09, Z36, Z46, Z48, Z50, Z51, Z57, Z59, Z61, Z63, Z64, P11. Obalony: Z55.

Waga wysoka, czyli zły wynik przy ustawieniach domyślnych na typowej płytce:

- **Z20**: na dwóch warstwach `clock-routing` nie patrzy na masę pod zegarem i nic o tym nie pisze.
- **Z24**: przy przejściu z masy na zasilanie `return-path` zalicza przelotkę masy, która tu nie działa, a odrzuca kondensator, który działa.

Waga średnia: Z05, Z07, Z08, Z09, Z10, Z11, Z12, Z13, Z21, Z25, Z26, Z27, Z28, Z34, Z40, Z46, Z54.

Najważniejsze grupy błędów:

1. **Rozpoznawanie po nazwie** (Z26, Z27, Z28) razem z brakiem informacji, ile sieci rozpoznano (Z61). Na płytce `jetson-agx-thor-baseboard` 58 z 69 błędów `decoupling` dotyczy sieci, które nie są zasilaniem.
2. **Droga powrotna** (Z20, Z21, Z24, Z25).
3. **Ochrona portu** (Z12, Z13): koralik w szereg i filtr RC przed układem nie zmniejszają ładunku ESD tak, jak zakłada program.
4. **Części niemontowane** (Z10) i kondensatory dowolnej wartości (Z11).
5. **Harmoniczne tylko przy wpisanej częstotliwości** (Z05) i moc wielu torów radiowych (Z54).

Sprzeczności między punktami:

- Z04 i P06: rację ma Z04, ale tylko na krawędzi zakresu lub przy stopniu limitu. Wewnątrz zakresu granica z P06 jest poprawna.
- Z51 i P13: wzór jest poprawny dla pola dalekiego; dla małej anteny błąd znika od około 5–10 cm.
- Z36 i P08: wartość λ/20 jest policzona dobrze, spór dotyczy tylko tego, do czego się ją stosuje.
- Z64 i N01: ostrzeżenie dla 1,6 mm znika, gdy przelotka leży dokładnie w środku zacisku, bo jest wtedy liczona dwa razy.

## Czego nie sprawdzono

- Nieotwarte źródła: ADI AN-333 i AN-136, Keysight AN 150, ITU-T K.91, ST AN4275, IEC 61000-4-7, tekst IEC 61000-4-29, tabele IEC 61000-6-1 i 61000-6-2, dokładna maska filtrów odbiornika R&S. Treści tych dokumentów nie przytaczam.
- Zmiany listy norm EMC w Dzienniku Urzędowym po 19.09.2022 (P15). EUR-Lex był niedostępny.
- Istnienie IEC 61000-4-2:2025 i 61000-4-29:2026 potwierdzają tylko wyniki wyszukiwania w katalogach norm (Z57).
- Pełny EMCValidator na `jetson-agx-thor-baseboard` nie skończył się w kilkanaście minut w kompilacji debug i został przerwany; policzyłem tylko `decoupling`. Czasu w kompilacji release nie mierzyłem.
- Niczego nie porównano z pomiarem na prawdziwej płytce. Symulacje ESD używają prostego modelu układu (diody i rezystancja 0,5–20 Ω).

## Otwarte źródła

- Prawo: 47 CFR 15.107 (govinfo.gov, wyd. 2023); 1999/519/WE (kopia na pleanala.ie); decyzje (UE) 2025/893, 2026/2003, 2023/2669 (boe.es); listy zbiorcze Komisji dla RED i EMC (ta druga z 19.09.2022).
- Normy: ETSI EN 300 328 V2.2.2, EN 301 489-1 V2.2.3 (etsi.org); IEC 61000-4-2:2008, 61000-4-4:2012, 61000-4-5:2014 (kopie na itu.int, materiały szkolenia z 2016 r.); ITU-R BS.1698-1; z IEC 61000-6-1:2016 i 61000-6-2:2016 tylko darmowe podglądy bez tabel.
- Producenci: TI TPS54331 (SLVS839), SCAA082A, SLAA530B, SPRACP4A, SLLA414A, SLAAE45, SBAA548A, HDMI Design Guide; ST AN5612, TN1517; karta analizatora R&S FSC; JLCPCB „Via Stitching in PCB Design”; LearnEMC, pytanie z 29.09.2025.

## Niezależność

Nie otwierałem innych przeglądów, planów ani notatek z wiedzą i nie szukałem ich śladów. Bez mojego działania zobaczyłem: nazwy katalogów innych przeglądów (007–009) w stanie gita, tytuły pięciu ostatnich commitów i spis pamięci projektu (same tytuły). Katalog roboczy sesji leżał w katalogu przeglądu 009; nie czytałem go. Tytuły i nazwy nie zawierały ustaleń o ocenianych punktach, ale tytuł commita `578ff04` mówi, że opis przeglądu CE był już poprawiany po próbie. Same twierdzenia z `punkty.md` podają liczby i przykłady, więc wskazały mi, czego szukać.
