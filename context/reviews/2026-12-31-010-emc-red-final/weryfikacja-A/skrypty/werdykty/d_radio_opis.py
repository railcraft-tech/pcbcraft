R, L, C, S = "uruchomienie", "lektura", "rachunek", "zrodlo"
W("Z51", "czesciowo", "blad-metody", "niska", f"{C} {L} {S}",
  "Krótki dipol 2,45 GHz, |H|² wobec wzoru pola dalekiego: +3,0 dB w 1,95 cm (λ/2π; na osi anteny |Er|² +9 dB), +1,5 dB w 3 cm, +0,6 dB w 5 cm, +0,2 dB w 10 cm, 0 dB w 20 cm. 2D²/λ: antena 3 cm 1,5 cm, 10 cm 16,3 cm, 30 cm 147 cm. Duża apertura (D 0,3 m, EIRP 20 dBm, 20 cm): wzór 0,199 W/m², górna granica pola bliskiego 0,071 W/m²",
  "ITU-R BS.1698-1 (05/2023) 2.1.2: pole dalekie od 2D²/λ dla D dużego wobec λ, w innym razie dalej niż 10 λ; 3.2: wzór obowiązuje od 2D²/λ, bliżej lub poza osią na ogół daje wartość za dużą. ITU-T K.91: nie udało się otworzyć",
  "λ/(2π) rzeczywiście nie jest granicą pola dalekiego, ale błąd w stronę niebezpieczną dotyczy tylko małej anteny bliżej niż około 5 cm. Dla dużej anteny wzór jest ostrożny, a nie zbyt łagodny. Uwaga programu już mówi „far from the antenna … not for a large antenna”.",
  "Przy typowych 20 cm błąd wynosi 0 dB, a wymagane odległości poniżej 5 cm oznaczają moce, przy których i tak decyduje SAR lub próg mocy, nie gęstość mocy.",
  "Nie podawać werdyktu z odległości poniżej około λ/2 (6 cm przy 2,4 GHz) albo dodać uwagę; opcjonalny wymiar anteny `size` do sprawdzenia 2D²/λ.")
W("Z52", "potwierdzony", "udokumentowane-ograniczenie", "niska", f"{R} {C} {S}",
  "2 × 35 dBm w 20 cm: 2 × 6,29 = 12,6 W/m², 1,26 limitu, `passed` z uwagą „each entry alone; what sends at the same time adds up”. Realne: 20 dBm 0,199 W/m², LTE 23 dBm 0,397, WLAN 30 dBm 1,99, GSM w szczycie 33 dBm 3,97; Wi-Fi 20 dBm + LTE 23 dBm = 6 % limitu",
  "1999/519/WE, zał. IV (kopia, otwarta): suma stosunków gęstości mocy do poziomów odniesienia ma być ≤ 1",
  "Uwaga w wyniku mówi wprost o sumowaniu, więc to nie jest ukryty błąd.",
  "Przekroczenie wymaga dwóch nadajników po ponad 3 W EIRP w 20 cm; przy 2,4 GHz pozwala na to najwyżej limit innego regulatora niż UE.",
  "Dodać jeden wiersz z sumą stosunków dla wpisów o tej samej odległości (`failed` tylko, gdy wpisy oznaczono jako jednoczesne).")
W("Z53", "potwierdzony", "blad-implementacji", "niska", f"{R} {L}",
  "Strefa F.Cu 32–50 i B.Cu 30–50 mm, ścieżka CLK w strefie: `passed`, w uwadze tylko „on B.Cu”; DRC: items_not_allowed. Ten sam obrys po obu stronach, ale inna kolejność wierzchołków: też `passed`. Ten sam obrys i kolejność: `failed`",
  "antenna.rs: strony łączy się tylko przy równości `other.occupied == area.occupied`, inaczej zostaje jedna strefa",
  "Wystarczy inna kolejność wierzchołków tego samego obrysu, a nie dopiero różny obrys.",
  "Biblioteczne moduły radiowe mają zwykle jedną strefę obejmującą wszystkie warstwy, więc przypadek jest rzadki; naruszenie i tak zgłasza DRC KiCada.",
  "Wziąć wszystkie strefy zakazu, które nakładają się na strefę anteny, każdą na jej warstwach, zamiast porównywać obrysy.")
W("Z54", "potwierdzony", "brak-funkcji", "srednia", f"{R} {L} {S}",
  "17 dBm na tor, 2 dBi: program 19 dBm, `passed` z zapasem 1 dB. Według normy dla 2 torów: 17 + 3 + 2 = 22 dBm, z formowaniem wiązki (+3 dB) 25 dBm, limit 20 dBm",
  "EN 300 328 V2.2.2 (otwarta) 5.4.2.2.1.2: krok 2 sumuje próbki mocy ze wszystkich portów, krok 6 Pout = A + G + Y (Y: zysk z formowania wiązki); limit 20 dBm w 4.3.2.2.3. docs/product.md:31 nie rozróżnia toru i sumy",
  "", "Moduły Wi-Fi 2×2 są zwykłe, a karty katalogowe podają często moc na tor; kto wpisze taką liczbę, dostanie `passed` przy przekroczeniu o 2 dB lub więcej.",
  "Najmniejsza zmiana: zdanie w product.md i w uwadze wyniku: „power: suma wszystkich torów; gain: razem z zyskiem formowania wiązki”. Lepiej: opcjonalne klucze `chains` i `beamforming`.")
W("Z55", "obalony", "poprawne", "brak", f"{R} {S}",
  "Limit 10 dBm z `bandwidth` 1 MHz: ślad RMS z RBW 1 MHz o szczycie 12 dBm `failed`, 8 dBm `passed`; ślad z RBW 100 kHz lub 10 kHz: brak wyniku („decides nothing: measure again there, rms with 1 MHz”)",
  "EN 300 328 V2.2.2 (otwarta) 4.3.2.3 i 5.4.3.2.1: opcja 2 to właśnie najwyższy punkt śladu z detektorem RMS i RBW 1 MHz; opcja 1 (sumowanie w oknie) jest drugą, dopuszczoną drogą",
  "Porównanie pojedynczych punktów jest błędne tylko przy wąskim RBW, a wtedy program odmawia werdyktu. Przy RBW 1 MHz jest zgodne z opcją 2 normy.",
  "Program wymusza warunek, w którym porównanie punkt po punkcie jest metodą z normy.",
  "Opcjonalnie dopisać przy przykładzie: detektor RMS, RBW 1 MHz, max hold, 1 minuta.")
W("Z56", "potwierdzony", "opis", "niska", f"{C} {L}",
  "Rzeczywiste linie Fouriera trapezu, 50 MHz/4 ns minus 5 MHz/1 ns (najwyższa linia w paśmie): +16 dB (30–100 MHz), +11 (100–230), +4 (230–400), +2 (400–700), +6 dB (700–1000); obwiednia +20…+8 dB. Dopiero przy tym samym zegarze 1 ns jest gorsze od 4 ns, do 12 dB powyżej 300 MHz",
  "emc-design.md:18 ma dokładnie to zdanie",
  "Najwyższe linie wychodzą +2 do +16 dB, więc w paśmie 230–700 MHz różnica jest mniejsza niż 8 dB, ale nigdzie nie zmienia znaku.",
  "Wniosek „liczy się czas zbocza” jest słuszny, ale przykład temu przeczy: dziesięć razy wyższa częstotliwość przeważa w całym paśmie 30–1000 MHz.",
  "Zamienić przykład: „zegar 10 MHz ze zboczem 1 ns jest powyżej 300 MHz o 12 dB gorszy niż ze zboczem 4 ns”.")
W("Z57", "czesciowo", "opis", "niska", f"{L} {S}",
  "Rok wydania podaje w dokumentacji tylko tests.md:33 (4-2:2008); „4-29:2000” nie występuje nigdzie, PortImmunity.md cytuje 4-29 bez roku",
  "Katalogi norm (IEC, BSI, EVS; tylko wyniki wyszukiwania): IEC 61000-4-2:2025 (wyd. 3) i IEC 61000-4-29:2026 (wyd. 2) istnieją. EN 301 489-1 V2.2.3 (otwarta) odwołuje się do EN 61000-4-2 z 2009 r.",
  "Powołanie na 4-29:2000 nie istnieje. Cytowanie wydania 2008 dla 4-2 nie jest błędem, bo do niego odwołują się normy zharmonizowane.",
  "Nowsze wydania są faktem, ale do domniemania zgodności liczy się wydanie wskazane w normie zharmonizowanej.",
  "Jedno zdanie: „stosuj wydanie, do którego odwołuje się Twoja norma zharmonizowana; nowsze wydanie 4-2 jest z 2025 r.”.")
W("Z58", "potwierdzony", "opis", "niska", f"{L} {S}",
  "compliance-eu.md:62 wymienia tylko EN 62311 i EN 62479; wiersz 84 każe „szukać normy dla urządzeń noszonych”, bez numeru",
  "Decyzja (UE) 2026/2003 (tekst w boe.es, otwarty; motywy 6–7, zał. wiersz 4 ter): EN 50566:2017 z A1:2023 i A2:2025. Lista zbiorcza Komisji dla RED: cytowana od 07.09.2026, wersja z samą A1 wycofana 07.03.2028; cytowana jest też EN 50360:2017 z A1",
  "", "Dla urządzeń noszonych jest to jedyna droga z domniemaniem zgodności dla art. 3 ust. 1 lit. a w zakresie SAR, a opis jej nie podaje.",
  "Dopisać wiersz z EN 50566 (noszone przy ciele) i EN 50360 (przy uchu).")
W("Z59", "czesciowo", "brak-funkcji", "niska", f"{L} {R} {S}",
  "Brak „61000-4-6” w docs i skills; uwaga `long_cable` w port-protection wymienia tylko burst i surge. O zaburzeniach RF na kablach mówią jednak: SKILL.md certyfikacji:78, tests.md:28 i szablon raportu review-pcb-ce:54",
  "EN 301 489-1 V2.2.3 (otwarta) 9.5.1: porty sygnałowe i sterujące z kablem ponad 3 m, te same co przy seriach impulsów w 9.4.1",
  "Testu nie ma i wynik programu o tym milczy, ale umiejętności dla agenta wymieniają to badanie (bez numeru normy).",
  "Badanie jest wymagane na tych samych portach; to brak zakresu, a nie zły werdykt.",
  "Do uwagi dodać „and radio on cables (IEC 61000-4-6)”.")
W("Z60", "potwierdzony", "brak-funkcji", "niska", f"{C} {L}",
  "1,257·10⁻⁶·100 MHz·1 m·5 µA/10 m = 63 µV/m = 36,0 dBµV/m; limit klasy B 30 dBµV/m w 10 m",
  "Ten sam przykład jest w emc-design.md:9",
  "Narzędzie nie zna prądu współbieżnego, a z samej płytki nie da się go wiarygodnie wyliczyć; zna tylko częstotliwości i długości kabli.",
  "Rachunek jest poprawny. Możliwa jest wyłącznie funkcja odwrotna: dopuszczalny prąd dla podanego kabla.",
  "Opcjonalna uwaga informacyjna: „przy kablu L i częstotliwości f limit odpowiada prądowi I µA; zmierz go cęgami”.")
W("Z61", "czesciowo", "opis", "niska", f"{R} {L}",
  "Na płytkach próbnych i demonstracyjnych `clock-routing`, `crosstalk`, `diff-pair-skew` przechodzą bez żadnej uwagi, także gdy nie rozpoznano ani jednego zegara lub pary",
  "", "Trzy sprawdzenia podają zakres: `pair-impedance` („no pair of USB, HDMI, or Ethernet”), `port-protection` („no pin was looked at…”), `return-path` (gdy brak sygnałów ze zmianą płaszczyzny). „Żadna” jest więc przesadą.",
  "Cisza ukrywa błędy rozpoznawania nazw z Z26–Z28: użytkownik nie widzi, że zegara nie sprawdzono.",
  "Wspólna uwaga: „N zegarów, M par, K szyn, P portów” z kilkoma nazwami; `passed` przy zerze oznaczyć jako brak wyniku.")
W("Z62", "potwierdzony", "brak-funkcji", "niska", f"{L} {R}",
  "`burst` to źródło między siecią styku a masą płytki w jednym obwodzie na raz",
  "disturbance.rs; IEC 61000-4-4:2012 (kopia na stronie ITU): klamra pojemnościowa sprzęga na wszystkie żyły kabla naraz",
  "", "Na płytce bez obudowy i uziemienia większość prądu serii płynie jako współbieżny przez całą płytkę; tego model jednej linii nie pokaże. Dla samej ochrony styku model jest ostrożny.",
  "Zdanie w PortImmunity.md: wynik dotyczy jednej linii względem masy płytki, nie całego kabla.")
W("Z63", "czesciowo", "opis", "niska", f"{L} {S}",
  "Rozdział „Where the limits of some checks come from” obejmuje esd-path, port-protection, clock-routing, converter-loop i pair-impedance. emc-design.md: „io-filtering accepts 25 mm: aim at 10” oraz „Must: within 10 mm”",
  "EMCValidator.md, emc-design.md:49,170; TI SPRACP4A (otwarta) dopuszcza 200 mil (5 mm) dla przelotki powrotnej",
  "Promień `return-path` ma uzasadnienie w routing.md (około 1 mm, co najmniej 2 mm). Rozbieżność 25 i 10 mm jest w dokumentacji nazwana wprost, choć nieuzasadniona.",
  "Progi są rozsądnymi regułami kciuka, brakuje tylko tej informacji.",
  "Dopisać przy każdym z tych progów „reguła praktyczna, nie z normy” i obniżyć próg `io-filtering` (ostrzeżenie od 10 mm).")
W("Z64", "czesciowo", "opis", "niska", f"{R}",
  "Dwie warstwy, 1,6 mm: jedna przelotka obok zacisku daje 1,5–2,3 mm i ostrzeżenie; dwie przelotki `passed`; cztery warstwy zawsze `passed`; przelotka dokładnie w środku zacisku `passed` (błąd N01). Demonstracyjny StickHub: 5 ostrzeżeń, 1,7–1,9 mm",
  "", "Nie „na każdej płytce 1,6 mm”: tylko gdy masa jest po drugiej stronie laminatu (płytki dwuwarstwowe) i przelotka jest jedna.",
  "Ostrzeżenie jest fizycznie uzasadnione: 1,6 mm przelotki to około 1 nH, czyli 30–40 V przy 8 kV; druga przelotka je usuwa.",
  "W komunikacie podać radę „dodaj drugą przelotkę obok”.")
W("Z65", "potwierdzony", "blad-implementacji", "niska", f"{R} {L}",
  "In1 bez płaszczyzny, masa 1,3 mm niżej, odstęp ścieżek 0,65 mm: `crosstalk` i `board-edge` passed (3h liczone od In1). Ten sam układ dostaje `failed` w `stackup` i ostrzeżenie w `clock-routing`",
  "", "Warunek pokrywa się z błędem, który program i tak zgłasza w `stackup`.",
  "Warstwa sąsiednia bez masy pod sygnałem jest rzadka na płytkach czterowarstwowych i jest osobno zgłaszana.",
  "Liczyć wysokość do najbliższej warstwy, którą `stackup` uznał za płaszczyznę.")
W("Z66", "potwierdzony", "udokumentowane-ograniczenie", "niska", f"{R} {L}",
  "Zapad do 0 V przez 1 ms: bez diody VBUS −5 mV (kondensator 470 µF opróżniony do źródła), `failed`; z diodą 23,3 V, `passed`",
  "PortImmunity.md:48 każe dodać diodę, gdy chodzi o wyjętą wtyczkę. Tekstu IEC 61000-4-29 nie otwarto; streszczenie katalogowe potwierdza przerwy o małej i dużej impedancji źródła",
  "", "Domyślny przypadek jest trudniejszy, a drugi można uzyskać według dokumentacji.",
  "Opcja `open: true` dla `dip`, zamiast rady o diodzie.")
W("Z67", "potwierdzony", "udokumentowane-ograniczenie", "niska", f"{R} {S}",
  "R 100 Ω i 1 nF na linii: 100 pF 68,9 V, 300 pF 127 V, 1 nF 187 V",
  "IEC 61000-4-4:2012 (kopia na stronie ITU): pojemność klamry zależy od kabla; zamiast klamry dopuszcza kondensatory (100 ± 20) pF",
  "100 pF nie jest wartością dowolną: norma sama dopuszcza ją jako zamiennik klamry. Uwaga wyniku i dokumentacja podają zakres do 1 nF.",
  "Wynik zależy od tej wartości do 2,7 raza, ale jest to napisane, a wartość jest ustawialna.",
  "Zalecić w PortImmunity.md drugi przebieg z 1 nF dla długiego kabla.")
W("Z68", "potwierdzony", "udokumentowane-ograniczenie", "niska", f"{L}",
  "Nie dotyczy: sprawdzono tylko klucze testu i dokumentację, bez próby", "SpectrumLimits.md:84: „A sweep that is too fast for its bandwidth reads too little, and the test cannot see that”",
  "O zbyt szybkim przemiataniu dokumentacja uprzedza; brakuje tylko wzmianki o emisji przerywanej (max hold, liczba przemiatań).",
  "Program dostaje gotowy ślad i nie ma z czego tego odczytać; może najwyżej zapytać.",
  "Zdanie: dla emisji przerywanej używać max hold przez wiele przemiatań; opcjonalne pole `dwell` przepisywane do dowodu.")
W("P10", "potwierdzony", "poprawne", "brak", f"{C}",
  "Linia mikropaskowa bez maski (własna metoda momentów): 5,94–6,10 ps/mm przy h 0,1–0,2 mm i 5,66–5,76 przy h 1,5 mm; wewnątrz 7,00 (εr 4,4), 6,67 ps/mm (εr 4,0)",
  "", "5,5 ps/mm na zewnątrz jest o 3–10 % za małe, maska jeszcze zwiększa opóźnienie.",
  "Dla różnicy długości w parze oba składniki leżą na tej samej warstwie, więc błąd wynosi najwyżej 10 % różnicy.", "")
W("P11", "czesciowo", "opis", "niska", f"{C} {L} {S}",
  "Ścieżka nad masą odległą o 1,5 mm: 0,61–0,82 nH/mm, odległą o 0,2 mm: 0,25–0,42; przelotka 1,5 mm: 0,63–1,2 nH (program 0,82); 2 A w 5 ns na 6 nH = 2,4 V; 8 kV: średnio 30 A/ns między 10 a 90 %, największa stromość przebiegu z normy 37,5 A/ns, czyli 30–38 V na 1 nH",
  "IEC 61000-4-2:2008 (kopia na stronie ITU): wzór przebiegu i 30 A przy 8 kV",
  "0,7 nH/mm jest wartością dla przelotki i dla ścieżki nad masą odległą o około 1,5 mm. Dla ścieżki 0,2 mm nad płaszczyzną jest to 0,25–0,42 nH/mm, więc 0,7 zawyża około dwa razy, w stronę ostrożną.", "Pozostałe liczby się zgadzają. Własny opis narzędzia (recipes.md:240) podaje dla 0,2 mm słusznie 0,3 nH/mm.", "W EMCValidator.md:211 dopisać: „nad bliską płaszczyzną około połowy tego”.")
W("P12", "potwierdzony", "poprawne", "brak", f"{R} {C}",
  "Pary: program 103,8 i 89,0 Ω, własna metoda momentów bez maski 107,9 i 92,4 Ω (−4 %, program liczy maskę). Ścieżki: program 0,412, 0,265, 0,806, 0,642 nH/mm, własny rachunek 0,389–0,422, 0,249–0,261, 0,768–0,819, 0,614–0,636",
  "", "", "Różnice 0–5 % w obie strony dają się wyjaśnić maską i dyskretyzacją.", "")
W("P13", "potwierdzony", "poprawne", "brak", f"{R} {C} {S}",
  "10 W/m² ↔ 61,4 V/m; EIRP 18 dBm osiąga 10 W/m² w 2,24 cm, jak w dokumentacji; 17 dBm + 2 dBi = 19 dBm",
  "1999/519/WE zał. III tab. 2 (kopia, otwarta): 2–300 GHz 61 V/m, 0,16 A/m, 0,20 µT, 10 W/m²", "Dotyczy jednego toru i pola dalekiego (zob. Z51, Z54).", "Wszystkie cztery wielkości zgadzają się z własnym rachunkiem i z tabelą zalecenia.", "")
W("P15", "potwierdzony", "poprawne", "brak", f"{S} {L}",
  "RED: EN 300 328 V2.2.2 od 06.02.2020; EN 301 893 V2.2.1 od 15.05.2025, V2.1.1 do 15.05.2028; EN 303 687 V1.1.1 z zastrzeżeniami; EN 18031-1/-2/-3:2024 z zastrzeżeniami; EN 62311, EN 62479 i EN 62368-1 nie są cytowane. EMC: EN 55032:2015+A11:2020, EN 55035:2017+A11:2020",
  "Listy zbiorcze Komisji dla RED (aktualna) i EMC (z 19.09.2022), decyzje (UE) 2025/893, 2026/2003, 2023/2669 (boe.es)",
  "Zmian listy EMC po wrześniu 2022 r. nie sprawdzono w Dzienniku Urzędowym (EUR-Lex niedostępny).", "Wszystkie sprawdzone wpisy się zgadzają.", "")
W("P17", "potwierdzony", "poprawne", "brak", f"{C} {R}",
  "tr 1 ns, εr 4,4: 71,5 mm. USB 480 Mb/s, 500 ps/6: 15,2 mm przy 5,5 ps/mm, 13,9 mm przy 6 ps/mm, 11,9 mm przy pełnym εr 4,4",
  "", "Oba kryteria używają różnych ułamków zbocza (1/2 w obie strony i 1/6), więc nie są jedną regułą; opis powinien to powiedzieć.",
  "Oba są zwykłymi regułami praktycznymi, a 15 mm mieści się w ich rozrzucie.", "")
W("N01", "potwierdzony", "blad-implementacji", "niska", f"{R} {L}",
  "`esd-path`, przelotka 1,6 mm, próg pomocniczy `groundMm` 0,1: przelotka dokładnie w środku zacisku masy 0,8 mm, przesunięta o 0,01 lub 0,1 mm 1,6 mm (wyniki/b6_nazwy.txt)",
  "way_to_ground w regule esd-path", "",
  "Ustalenie spoza listy. Przelotka w środku zacisku jest liczona dwa razy, jako dwie równoległe drogi (zacisk i przelotka), więc droga wychodzi o połowę krótsza i ostrzeżenie dla 1,5 mm na płytce dwuwarstwowej znika.",
  "Usuwać powtórzone tuleje o tym samym środku przed złożeniem dróg równoległych.")
