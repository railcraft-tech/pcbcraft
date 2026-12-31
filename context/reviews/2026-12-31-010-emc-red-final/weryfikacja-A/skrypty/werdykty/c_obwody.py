R, L, C, S = "uruchomienie", "lektura", "rachunek", "zrodlo"
W("Z44", "potwierdzony", "blad-metody", "niska", f"{R} {C} {L}",
  "Strata szczytu w połowie kroku siatki ≈ 10·log10(1+(Q·0,0115)²): Q 10: 0,02 dB, 20: 0,2, 30: 0,4–0,5, 50: 1,2, 100: 3,6, 150: 6,0 dB; program daje to samo (Q 100: 36,4 zamiast 40,0 dB; Q 150: 37,5 zamiast 43,5). Q 100 i limit 38 dB: from 100 kHz passed (36,4), 100,3 kHz failed (38,9); `points: 1000`: 39,8 dB",
  "docs/tests/FrequencyResponse.md: 200 punktów na dekadę domyślnie, „fewer of them can miss its top”; schemat dopuszcza do 1000",
  "Błąd jest istotny dopiero od Q około 50. Filtry zasilania z ceramiką i dławikiem mają zwykle Q 5–20 (np. 4,7 µH/10 µF, 45 mΩ: Q około 15), gdzie błąd wynosi do 0,2 dB. Q 100–150 to pojedyncze cewki w.cz. lub kwarce.",
  "Zjawisko i zależność od `from` są prawdziwe, ale w typowych układach błąd jest mniejszy od niepewności danych. Dla `harmonics_of` można go usunąć za darmo.",
  "Dla `harmonics_of` dodać częstotliwości n·f do punktów symulacji (lista zamiast siatki); dla całego zakresu doliczyć punkty wokół znalezionego maksimum.")
W("Z45", "potwierdzony", "opis", "niska", f"{R} {S}",
  "Zwarcie, 1 kV: 2 Ω 483 A, 7,0/16,6 µs; 12 Ω 83,0 A, 2,72/22 µs (współczynnik 1,04 z normy); 42 Ω 21,95 A, 1,46/14 µs",
  "IEC 61000-4-5:2014 (kopia na stronie ITU), tab. 5: 18 µF 8/20 µs, 9 µF+10 Ω 2,5/25 µs; tab. 6: 500 A i 83,3 A; tab. 8: 40 Ω + 0,5 µF 1,3/13 µs i 87 A przy 4 kV (21,8 A na 1 kV)",
  "Norma podaje dla 42 Ω wartość nominalną 1,3/13 µs; wartości modelu mieszczą się w ±30 %.",
  "Model jest dobry, błędne jest jedno zdanie dokumentacji, które przypisuje 8/20 µs wszystkim trzem impedancjom.",
  "Zmienić opis: „8/20 µs into a short with 2 Ω; with 12 Ω and 42 Ω the current is shorter (about 2.5/25 and 1.3/13 µs)”.")
W("Z46", "czesciowo", "blad-metody", "srednia", f"{R} {S}",
  "Wejście 24 V z diodą, limit 36 V, co 10 µs. 54 układy (1–4,7 µF, 5–50 mA, 0,5–2 kV, z i bez 100 nF przed diodą): 31 przekracza limit przy 75 impulsach; przy domyślnych 3 impulsach 20 z nich daje ostrzeżenie, a 11 passed. Przykłady passed→failed: 2,2 µF/20 mA/500 V 24,3→38,8 V; 1 µF/5 mA/2 kV ze 100 nF 27,2→43,0 V. Układ 2,2 µF/5 mA/500 V: 3 impulsy ostrzeżenie „gets above 36 V if it goes on like this”, 75 impulsów 43,2 V. Przy 5 kHz (co 200 µs) ten układ: 28,7 V, passed. TVS przed diodą: 1,46 µJ wobec 1,46 mJ",
  "TI SBAA548A 3.1: 75 impulsów w serii, 15 ms przy 5 kHz lub 0,75 ms przy 100 kHz, co 300 ms; IEC 61000-4-4:2012: to samo i „100 kHz is closer to reality”; EN 301 489-1 V2.2.3, 9.4.2: 0,5 kV i 5 kHz (100 kHz tylko dla xDSL)",
  "Dla podanego układu (2,2 µF, 5 mA, 500 V) nie odtworzyłem 27,2 i 61 V: u mnie jest ostrzeżenie i 43,2 V. Program często sam ostrzega, że sygnał rośnie ku limitowi. Narastanie zależy silnie od częstotliwości: przy 5 kHz, które stosuje EN 301 489-1, jest wielokrotnie mniejsze.",
  "Zaliczenie na podstawie 3 z 75 impulsów jest błędne, gdy kondensator za diodą nie zdąży się rozładować, a dla energii jest błędne zawsze o czynnik rzędu 25 lub więcej. Program podaje uwagę, ale stan pozostaje `passed`.",
  "Energię mnożyć przez 75/`pulses` przed porównaniem z limitem. Dla sygnałów, które dryfują, ekstrapolować do 75 impulsów lub policzyć całą serię (750 µs liczy się u mnie w około sekundę) i dopiero wtedy zaliczać.")
W("Z47", "potwierdzony", "blad-implementacji", "niska", f"{R} {L}",
  "`pulses: 75`: „between the pulses VIN moves from 23.7 V to 43.2 V, and further in a whole burst”; dla energii uwaga znika poprawnie", "port_immunity.rs: warunek `is_whole` jest tylko w gałęzi energii", "",
  "Sprzeczna uwaga po całej serii; nie wpływa na stan.", "W `drift` zwracać `None` (albo tekst bez „and further…”) dla `pulses >= WHOLE_BURST`.")
W("Z48", "czesciowo", "opis", "niska", f"{S} {L}",
  "Stałe w kodzie: serie > 3 m, udar > 30 m; wynik to tylko zdanie w uwadze",
  "IEC 61000-6-1:2016 i 6-2:2016 (podglądy), pkt 3.6: „long distance line: … inside a building is longer than 30 m, or which leaves the building (including a line installed outdoors)”; EN 301 489-1 V2.2.3, 9.8.2.1: porty sieci przewodowej z kablem na zewnątrz bez progu długości, 9.8.2.2: w budynku powyżej 30 m; IEC 61000-4-5:2014: bez badania do 10 m; plakat o odporności (TI E2E): 61000-6-1:2001 zasilanie DC > 10 m, 6-2:2005 linie sygnałowe > 30 m i DC podłączone do sieci rozdzielczej. Tabel 2–4 z wydań 2016 podglądy nie zawierają",
  "30 m jest poprawnym progiem dla linii sygnałowych wewnątrz budynku (także w wydaniach 2016). Brakuje przypadku linii wychodzącej z budynku i portów DC; tego, że 6-1:2005 nie wymaga udaru na portach sygnałowych, nie sprawdziłem w samej normie.",
  "Zarzut jest słuszny dla linii na zewnątrz i portów zasilania. Skutek jest mały, bo kod niczego nie ocenia, tylko przypomina, a skill certyfikacji osobno wymienia linię wychodzącą z budynku.",
  "Dodać `outdoor: true` przy porcie (udar bez progu długości) i zmienić uwagę na „longer than 30 m inside a building, or any that leaves it”.")
W("Z49", "potwierdzony", "brak-funkcji", "niska", f"{S} {L}",
  "Zdarzenie `surge` ma tylko drogi 2, 12 i 42 Ω z generatora 1,2/50 µs",
  "EN 301 489-1 V2.2.3, 9.8.2.1: dla symetrycznych portów sieci przewodowej połączonych wprost z kablem zewnętrznym 1 kV, impuls 10/700 µs; dla niesymetrycznych 1,2/50 µs; IEC 61000-4-5:2014, 7.x i załącznik A (normatywny): 10/700 µs dla symetrycznych linii zewnętrznych, generator 1,2/50 „in all other cases”",
  "Dotyczy tylko symetrycznych linii telekomunikacyjnych (xDSL, telefon); dla zwykłego czujnika na zewnątrz 1,2/50 µs i 42 Ω jest właściwe.",
  "Takie porty są rzadkie wśród płytek, dla których narzędzie powstało, ale impuls niesie dużo więcej energii (5/320 µs), więc zalecenie bez zastrzeżenia może mylić.",
  "W tests.md:29 dopisać: „a symmetrical telecom line that leaves the building is tested with 10/700 µs, which `surge` does not have”.")
W("Z50", "czesciowo", "opis", "niska", f"{C} {S}",
  "Pole impulsu 8/20 µs: 17,5 µs × szczyt; z napięciem zacisku 0,72→1,0 VC energia 1 kW: 16–17,5 mJ, czyli „moc razy 20 µs” (20 mJ) zawyża o 15–25 %. Wykładniczy o połowie po 20 µs: 28,9 mJ (zaniża o 30 %). 10/1000 µs: pole 1451 µs, więc 600 W × 1 ms = 0,6 J wobec 0,87 J",
  "ST AN316 (z wyszukiwarki): krzywa jest dla impulsu wykładniczego, a impuls prostokątny odpowiada wykładniczemu o czasie podzielonym przez 1,4; ST TN1517: PPP podaje się dla 10/1000 µs, czasem dla 8/20 µs, przeliczeń energii brak",
  "Trójkąt 10 mJ zaniża energię impulsu 8/20 µs (17,5 mJ), więc zarzut dwukrotnego błędu jest przesadzony.",
  "Przepis jest przybliżeniem dobrym do około ±30 %, co mieści się w dokładności odczytu krzywej logarytmicznej. Przy krzywej wykładniczej jest nawet po bezpiecznej stronie.",
  "Dopisać: „for 8/20 µs take 0.8 of it when the curve is for 8/20, the full value when it is for exponential pulses”.")
W("P01", "potwierdzony", "poprawne", "brak", f"{R} {S}", "4 kV w zwarcie: 14,91 A, narastanie 0,82 ns, 8,03 A w 30 ns, 4,04 A w 60 ns", "IEC 61000-4-2:2008 (kopia na stronie ITU): 3,75 A/kV, 0,8 ns, 2 A/kV w 30 ns, 1 A/kV w 60 ns", "", "Odchyłki poniżej 1 % przy tolerancjach ±15 i ±30 %.", "")
W("P02", "potwierdzony", "poprawne", "brak", f"{R} {S}", "50 Ω: 500 V z 1 kV, 5,1/48,4 ns; 1000 Ω: 955 V, 5,1/49,3 ns; 75 impulsów co 10 µs = 0,75 ms", "IEC 61000-4-4:2012, 6.2 i tab. 2: 5 ± 1,5 ns, 50 ± 15 ns, 0,5 i 0,95 poziomu; 15 ms przy 5 kHz lub 0,75 ms przy 100 kHz", "Model pomija szeregowe 10 nF generatora; na wyniki narastania miało to mały wpływ (43 wobec 51 V, w stronę niebezpieczną).", "Kształt i amplitudy zgodne z normą.", "")
W("P03", "potwierdzony", "poprawne", "brak", f"{R} {S}", "Rozwarcie 1 kV: 1009/1000/1000 V, czoło 1,47 µs, 50 µs; zwarcie: 483, 83,0 i 21,95 A", "IEC 61000-4-5:2014, tab. 4–6 i 8: 1,2 µs ±30 %, 500 A, 83,3 A, 21,8 A (±10 %, dla sygnałów ±20 %)", "Czoło napięcia 1,47 µs leży w tolerancji (0,84–1,56), ale nie jest nominalne 1,2. Dla 42 Ω norma podaje czas napięcia 38 µs ±30 %, model ma 50 µs.", "Amplitudy zgodne w granicach 4 %.", "")
W("P14", "potwierdzony", "poprawne", "brak", f"{C} {R}", "8 kV × 150 pF = 1,2 µC; na 1 µF 1,2 V; symulacja 1,16 µC", "", "", "Ładunek generatora; część zostaje w kondensatorze 150 pF modelu.", "")
W("P16", "potwierdzony", "poprawne", "brak", f"{R} {C}", "Trójkąt 0–2 V na 1 Ω, 4 µs: skuteczna 1,1547 (dokładnie 2/√3), energia 5,33333 µJ (dokładnie 16/3)", "", "", "(a²+ab+b²)/3 i (2(v0i0+v1i1)+v0i1+v1i0)/6 to dokładne całki iloczynu dwóch funkcji liniowych.", "")
