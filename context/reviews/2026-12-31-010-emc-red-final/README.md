# Raport końcowy: sprawdzanie EMC i RED w pcbcraft

31 grudnia 2026 · badany stan: commit `578ff04` · kod programu niezmieniony

**Najpoważniejszy problem to ciche `passed`: reguła nie rozpoznaje układu i nie mówi, że go nie sprawdziła.** Większość błędów ma dwie przyczyny:

- **Droga powrotna prądu.** Program pyta, czy warstwa jest płaszczyzną, a nie, jaka to sieć i czy leży pod daną przelotką. Stąd [Z24](#z24), [Z25](#z25), [Z41](#z41), [Z20](#z20), [Z23](#z23) i [N02](#n02).
- **Rozpoznawanie sieci po nazwie.** `SPI_CLK_3V3` jest dla programu zasilaniem, a `VSW` nie jest węzłem przełączającym. Stąd [Z26](#z26), [Z27](#z27), [Z28](#z28) i [Z61](#z61).

Modele fizyczne są poprawne: przebiegi ESD, serii i udaru, przeliczenia jednostek, impedancja, EIRP i stan prawny. Błędy leżą w regułach, które te modele stosują.

| | Wysoka | Średnia | Niska | Razem |
|---|---|---|---|---|
| Potwierdzone | 3 | 17 | 34 | 54 |
| Potwierdzone częściowo | 0 | 5 | 10 | 15 |
| Obalone | – | – | – | 1 |

Do tego 17 twierdzeń, że coś jest poprawne: 15 się potwierdziło, dwa częściowo ([lista](#poprawne)).

## Jak powstał ten raport

1. Trzy raporty: [007](../2026-12-31-007-emc-red/README.md), [008](../2026-12-31-008-emc-red-independent/README.md) i [009](../2026-12-31-009-emc-red-independent-2/README.md).
2. Zebrałem z nich 85 twierdzeń w [neutralnej liście](punkty.md), bez podania, z którego raportu pochodzą.
3. Dwie niezależne weryfikacje, [A](weryfikacja-A/README.md) i [B](weryfikacja-B/README.md), sprawdziły każdy punkt w kodzie, próbą i w źródłach. Każda znalazła też jeden nowy błąd (N01, N02).
4. Rozbieżności rozstrzygnąłem sam, w kodzie, w źródłach i [własnymi próbami](rozstrzygniecia/) na osobnej kompilacji tego samego commita.

**Waga:** wysoka to częsty układ i zły werdykt o rzeczy ważnej dla emisji lub odporności. Średnia to zły werdykt w realnym, ale węższym przypadku. Niska to rzadki układ, mały błąd albo tylko opis. Żaden punkt nie jest krytyczny, bo program sam przedstawia się jako przegląd ryzyka przed laboratorium, a nie dowód zgodności.

## Kolejność napraw

| | Co zrobić | Usuwa |
|---|---|---|
| 1 | W każdej regule zależnej od nazw napisać, ile obiektów obejrzała, a przy zerze dać „brak wyniku”. To najtańsza zmiana i od razu odsłania resztę przeoczeń | Z61, Z19, częściowo Z08, Z20, Z27, Z28 |
| 2 | Płaszczyzna odniesienia: sprawdzać sieć i miedź w miejscu przelotki, brać bliższą płaszczyznę, a przy zmianie masa–zasilanie wymagać kondensatora | Z24, Z25, Z41, N02, Z23 |
| 3 | Na dwóch warstwach sprawdzać masę pod zegarem tym samym kodem co na czterech | Z20, Z21 |
| 4 | Słowo funkcji (CLK, SDA, TX, SW…) ma pierwszeństwo przed napięciem w nazwie; węzeł przełączający brać z pinów układu | Z26, Z28, Z27 |
| 5 | Odfiltrować części niemontowane i 0 Ω raz, w modelu EMC | Z10, Z17, Z18 |
| 6 | `port-protection`: ferryt bez elementu do masy oraz kondensator za rezystorem dają ostrzeżenie | Z12, Z13, Z14, Z15 |
| 7 | `diff-pair-skew`: droga między polami zamiast sumy miedzi, z przelotkami; próg HDMI | Z33, Z32, Z34 |
| 8 | `crosstalk`: sumować wspólną długość pary sieci, objąć warstwy wewnętrzne, podawać szacowany przesłuch | Z07, Z08, Z09 |
| 9 | Tolerancja częstotliwości w `harmonics_of`; pełna seria impulsów przed `passed` | Z05, Z46 |
| 10 | Pozostałe punkty o niskiej wadze, głównie zdania w dokumentacji | [tabele niżej](#niska) |

<a id="wysoka"></a>
## Waga wysoka

<a id="z20"></a>
### Z20 · Zegar nad przeciętą masą na dwóch warstwach przechodzi bez uwagi

**Co robi kod.** [`clock_routing.rs:132`](../../../crates/application/src/validate/emc/clock_routing.rs#L132) sprawdza przerwy w płaszczyźnie tylko, gdy płytka ma więcej niż dwie warstwy.

**Dowód.** Zegar 60 mm w poprzek przecięcia, nad szczeliną 45 mm i całkiem bez masy pod sobą: za każdym razem `passed`. To samo przecięcie na czterech warstwach daje ostrzeżenie. Obie weryfikacje odtworzyły to niezależnie.

**Źródło.** [TI SCAA082A, 1.6][scaa082a]: szczelina pod ścieżką powiększa pętlę prądu i promieniowanie. Dokumentacja programu zastrzega „when an inner layer exists” ([`EMCValidator.md:195`](../../../docs/user-guide/tests/EMCValidator.md#L195)), ale wynik o tym milczy.

**Poprawka.** Sprawdzać drugą warstwę tym samym kodem; `pours_below` już ją zwraca. Do tego czasu dać uwagę, że masy pod zegarem nie sprawdzono.

<a id="z24"></a>
### Z24 · Przy zmianie odniesienia z masy na zasilanie program żąda złej części

**Co robi kod.** [`returns.rs:57–83`](../../../crates/application/src/geometry/returns.rs#L57-L83) wie tylko, że płaszczyzna się zmieniła. Ratunkiem jest zawsze przelotka masy ([`returns.rs:162–197`](../../../crates/application/src/geometry/returns.rs#L162-L197)), także gdy druga płaszczyzna to +3V3.

**Dowód.** Stos F/GND/+3V3/B. Sama przelotka masy bez żadnego kondensatora daje `passed`; kondensator 100 nF między +3V3 i GND tuż obok daje `failed` z radą, by dołożyć przelotkę masy. Odtworzyły to obie weryfikacje i [moja próba](rozstrzygniecia/wyniki/proby.txt).

| Impedancja między płaszczyznami | 30 MHz | 100 MHz |
|---|---|---|
| Płytka 50 × 50 mm, bez kondensatora | 58–60 Ω | 17–18 Ω |
| Płytka 100 × 80 mm, bez kondensatora | 18–19 Ω | 5–5,6 Ω |
| Ze 100 nF obok przelotki | 0,1–0,4 Ω | 0,5–1,6 Ω |

**Źródło.** Własna wiedza programu mówi wprost: „Ground → power: 100 nF … A ground via cannot do it” ([`routing.md:29`](../../../dist/.skills/pcbcraft/knowledge/routing.md#L29)). To samo zaleca [TI SPRACP4A, 2.4][spracp4a].

**Zastrzeżenie.** Przewaga kondensatora znika powyżej 100–500 MHz, zależnie od wielkości płytki. Liczby z pierwotnego zarzutu dotyczyły tylko małej płytki.

**Poprawka.** Gdy płaszczyzny mają różne sieci, szukać w pobliżu zamontowanego kondensatora od 10 nF między tymi sieciami i tak sformułować radę.

<a id="z26"></a>
### Z26 · Sygnał z napięciem w nazwie jest brany za zasilanie

**Co robi kod.** [`roles.rs:55–64`](../../../crates/domain/src/net/roles.rs#L55-L64) uznaje sieć za szynę, gdy jakikolwiek człon nazwy jest napięciem. Lista wyjątków ([`roles.rs:5`](../../../crates/domain/src/net/roles.rs#L5)) zna EN, PG czy SENSE, ale nie CLK, SDA, TX ani SW.

**Dowód.** Błąd działa w obie strony:

- **Fałszywe `passed`.** `SPI_CLK` ma `failed` w `board-edge`, `return-path` i `crosstalk`. `SPI_CLK_3V3` w tym samym miejscu przechodzi wszystkie trzy.
- **Fałszywe `failed`.** Na publicznej płytce KiCada `jetson-agx-thor-baseboard` 60 z 69 zgłoszeń `decoupling` żąda kondensatora na sieciach takich jak `I2C0_SDA_1V8` czy `12V_BOOT` ([mój przebieg](rozstrzygniecia/wyniki/demo.txt)).

**Rozstrzygnięcie.** A dała wagę średnią, B wysoką. Przyjmuję wysoką: przyrostki `_3V3` i `_1V8` są powszechne, a skutek obejmuje cztery reguły naraz.

**Poprawka.** Słowo funkcji sygnału ma pierwszeństwo przed napięciem. Pomocny jest też typ pinu `power_in`. Regułę nazw opisuje [`EMCValidator.md:179–180`](../../../docs/user-guide/tests/EMCValidator.md#L179-L180), więc trzeba zmienić również opis.

<a id="srednia"></a>
## Waga średnia

### Droga powrotna i płaszczyzny

<a id="z21"></a>**Z21 · Szczelina nie jest zgłaszana poza zegarami na zewnątrz.** [`clock_routing.rs:118–170`](../../../crates/application/src/validate/emc/clock_routing.rs#L118-L170) pomija inne sieci (`SPI_MOSI`, pary), zegar na warstwie wewnętrznej i zegar, który ma na zewnątrz mniej niż połowę długości. Wszystkie te przypadki dały `passed` bez uwagi. Dokumentacja opisuje warunek, ale [TI SPRACP4A, 2.4][spracp4a] odnosi zasadę do każdej szybkiej ścieżki. *Poprawka:* sprawdzać przerwy na każdej warstwie i dla rozpoznanych par, a w uwadze wskazać skrypt `plane-gaps`.

<a id="z25"></a>**Z25 · Wspólna płaszczyzna bez pytania, która jest bliżej.** [`returns.rs:71–83`](../../../crates/application/src/geometry/returns.rs#L71-L83) uznaje odniesienie za to samo, gdy obie warstwy dzielą dowolną sąsiednią płaszczyznę. W stosie 0,1/0,55/0,11/0,55/0,1 mm przejście z F na trzecią warstwę daje „no signal via changes its reference plane”, choć 0,55/(0,55+0,11) = 83 % prądu płynie w drugiej płaszczyźnie. Zgodnie z [`stackup-impedance.md:19`](../../../dist/.skills/pcbcraft/knowledge/stackup-impedance.md#L19) taki sygnał wraca czwartą warstwą. *Poprawka:* za odniesienie brać płaszczyznę bliższą.

<a id="z41"></a>**Z41 · Wylewka na jednej czwartej płytki to już płaszczyzna.** Próg 25 % ([`returns.rs:22`](../../../crates/application/src/geometry/returns.rs#L22), [`stackup.rs:25`](../../../crates/application/src/validate/emc/stackup.rs#L25)) nie mówi, gdzie miedź leży. Przy 26 % `return-path` przechodzi także dla przelotki daleko od wylewki, przy 24 % daje `failed`. A dała wagę niską, bo `ground-plane` ostrzega o tej samej płytce. Przyjmuję średnią, bo to ostrzeżenie nie wskazuje przelotki. *Poprawka:* pytać, czy płaszczyzna istnieje w punkcie przelotki.

<a id="n02"></a>**N02 · Pola wylewek różnych sieci są sumowane.** Nowy błąd z weryfikacji B. [`planes.rs:9–31`](../../../crates/application/src/geometry/planes.rs#L9-L31) dodaje pole wszystkich wylewek masy i zasilania na warstwie. [Moja próba](rozstrzygniecia/wyniki/proby.txt), przelotka 37 mm od najbliższej wylewki tej warstwy:

| Warstwa wewnętrzna | `return-path` | `stackup` |
|---|---|---|
| GND na 13 % płytki | `failed` | `failed` |
| GND na 13 % i +3V3 na 13 %, po przeciwnych stronach | `passed` | `passed` |
| Pięć szyn, razem 28 % | `passed` | `passed` |

*Poprawka:* liczyć pole osobno dla każdej sieci, a najlepiej razem z Z41 sprawdzać miejsce.

### Rozpoznawanie i zakres

<a id="z27"></a>**Z27 · Zwykłe nazwy zegarów i par są pomijane.** `SPICLK`, `DCLK`, `CLKOUT`, `SWCLK` i `TCK` nie są zegarami, a `USBDP/USBDM`, `ETH_TXP/TXN` i `Net-(J1-D+)` nie są parami; para z różnicą 53 ps dostaje `passed` ([`roles.rs:179–184`](../../../crates/domain/src/net/roles.rs#L179-L184), [`roles.rs:305–325`](../../../crates/domain/src/net/roles.rs#L305-L325)). Na płytkach demonstracyjnych KiCada gorzej wypadają zegary: co najmniej 60 ze 187 sieci z CLK, SCK, OSC lub XTAL w nazwie nie zostało rozpoznanych. Pary były prawie zawsze rozpoznane. Dla CAN i RS-485 różnica 53 ps nie ma znaczenia. *Poprawka:* uznawać człon kończący się na CLK oraz końcówki P/N i +/−, gdy istnieje druga sieć pary.

<a id="z28"></a>**Z28 · Typowe nazwy węzła przełączającego są pomijane.** `VSW`, `PHASE`, `3V3_SW` i `SW_3V3` dają `passed` przy 160–400 mm², a `SW` i `LX` `failed` ([`switching_copper.rs:27`](../../../crates/application/src/validate/emc/switching_copper.rs#L27), [`roles.rs:189–204`](../../../crates/domain/src/net/roles.rs#L189-L204)). Na płytce Jetson pominiętych jest 14 z 14 węzłów. Klucz `nets` pomaga dla `VSW`, ale nie dla `3V3_SW`. Program zna te nazwy w innym miejscu ([`pins.rs:39`](../../../crates/domain/src/net/pins.rs#L39)). *Poprawka:* brać węzeł z pinów układu, jak robi to `converter-loop`, i uznawać `nets` przed regułą zasilania.

<a id="z61"></a>**Z61 · Wynik nie mówi, ile rozpoznano.** Na płytce bez zegarów, par, portów i układów dziewięć reguł daje `passed` bez żadnej uwagi. Pierwotne „żadna reguła” było przesadą: `return-path`, `port-protection`, `pair-impedance` i `cavity-resonance` opisują zakres. A dała wagę niską, B średnią. Przyjmuję średnią, bo to właśnie ukrywa Z26–Z28. *Poprawka:* „looked at 3 clock nets: …” albo „no clock net was recognized”.

### Przesłuch i pary różnicowe

<a id="z07"></a>**Z07 · Przesłuch zależy od podziału ścieżki na odcinki.** [`crosstalk.rs:91–95`](../../../crates/application/src/validate/emc/crosstalk.rs#L91-L95) odrzuca odcinki krótsze niż 5 mm, a [`crosstalk.rs:132–140`](../../../crates/application/src/validate/emc/crosstalk.rs#L132-L140) nie sumuje wspólnej długości. Jeden odcinek 12 mm daje `failed`, trzy po 4 mm `passed`, a 90 mm w kawałkach po 4,5 mm też `passed`. Na płytkach demonstracyjnych dotyczy to 14,5 %, 15,8 % albo 19,5 % par biegnących obok siebie; różnica wynika z definicji pary. Dokumentacja obiecuje „for at least `minParallelMm`” ([`EMCValidator.md:199`](../../../docs/user-guide/tests/EMCValidator.md#L199)). *Poprawka:* sumować wspólną długość pary sieci na warstwie.

<a id="z08"></a>**Z08 · Warstwy wewnętrzne nie są sprawdzane.** Odstęp 0,10 mm na 90 mm na In2.Cu daje `passed` bez uwagi, na F.Cu ostrzeżenie. Dokumentacja mówi „outer-layer tracks”, wynik nie. A dała wagę średnią, B niską. Przyjmuję średnią, bo od sześciu warstw większość szybkich ścieżek leży wewnątrz. *Poprawka:* objąć te warstwy albo dodać uwagę.

<a id="z09"></a>**Z09 · Na dwóch warstwach dopuszczalny odstęp zostawia duży przesłuch.** Limit to mniejsza z wartości 3h i 2W ([`crosstalk.rs:78–90`](../../../crates/application/src/validate/emc/crosstalk.rs#L78-L90)). Przy h = 1,5 mm odstęp 0,41 mm przechodzi, a przesłuch zbliżny sięga 19–21 %, wobec około 1,7–1,9 % na granicy dla czterech warstw. Ta wartość dotyczy długich linii: na 30 mm przy zboczu 1 ns zostaje 6,6 %. Źródła się różnią: LearnEMC (pytanie z 29.09.2025) zaleca 3h i nazywa regułę 3W mylącą, a [TI SCAA082A, 1.4][scaa082a] podaje dwie szerokości bez warunku na h. *Poprawka:* zostawić próg, ale podawać w uwadze szacowany przesłuch.

<a id="z33"></a>**Z33 · Różnica długości pary liczona jest z całej miedzi sieci.** [`diff_pair_skew.rs:42–49`](../../../crates/application/src/validate/emc/diff_pair_skew.rs#L42-L49) sumuje wszystkie odcinki. Odgałęzienie 6 mm do punktu pomiarowego daje fałszywe 33 ps, a takie samo odgałęzienie na drugiej linii potrafi ukryć prawdziwą różnicę. Złącze USB-C ma po dwa pola każdej linii, więc połączenie między nimi zawsze wchodzi do sumy. Mój rachunek drogi między polami, w ps, dla obu położeń wtyczki, bez przelotek:

| Para (płytka demonstracyjna) | Program | Rząd A | Rząd B | Status programu | Status według drogi |
|---|---|---|---|---|---|
| Jetson USB0 | 25,9 | 23,8 | 1,0 | `failed` | ostrzeżenie |
| Jetson USBC4 | 25,7 | 8,4 | 20,0 | `failed` | ostrzeżenie |
| CM5 USB2P | 26,1 | 21,3 | 2,7 | `failed` | ostrzeżenie |
| Jetson USBC0 | 44,5 | 32,7 | 7,3 | `failed` | `failed` |
| Jetson USB1 | 24,0 | 2,4 | 18,2 | ostrzeżenie | ostrzeżenie |
| Jetson USBC3 | 24,1 | 4,5 | 22,0 | ostrzeżenie | ostrzeżenie |
| CM5 USB_C | 16,3 | 18,1 | 3,0 | ostrzeżenie | ostrzeżenie |

A dała wagę niską i nie rozważyła USB-C. B dała wysoką, licząc 5,5 ps/mm na każdej warstwie; po uwzględnieniu warstw prawdziwe różnice wychodzą większe niż u B. Zmienia się status trzech par z siedmiu, i to tylko z `failed` na ostrzeżenie, dlatego przyjmuję wagę średnią. *Poprawka:* liczyć drogę między polami układu i złącza, a odgałęzienia zgłaszać osobno.

<a id="z32"></a>**Z32 · Przelotki nie wchodzą do różnicy długości.** Para, w której tylko jedna linia schodzi F→B→F, ma 0 ps, choć jedno przejście przez 1,6 mm to około 11 ps, a próg dla PCIe wynosi 5 ps ([`diff_pair_skew.rs:42–99`](../../../crates/application/src/validate/emc/diff_pair_skew.rs#L42-L99)). [TI SLAAE45][slaae45]: przelotki wydłużają ścieżkę, a ich liczba w parze ma być równa. Wszystkie siedem par z tabeli wyżej ma nierówną liczbę przelotek, więc przyjmuję wagę średnią (A: niska, B: średnia). *Poprawka:* doliczać wysokość przejścia razy 7 ps/mm.

<a id="z34"></a>**Z34 · Próg `failed` 5 ps dla HDMI nie jest granicą ze specyfikacji.** [`diff_pair_skew.rs:90`](../../../crates/application/src/validate/emc/diff_pair_skew.rs#L90) daje `failed` od 0,9 mm różnicy. [TI HDMI Design Guide][hdmi] przy zegarze TMDS 225 MHz dopuszcza 66 ps po stronie nadajnika i 178 ps odbiornika. Dla HDMI 2.x (6 Gb/s) ten sam ułamek to 25 ps. Pięć pikosekund jest dobrym celem projektowym. *Poprawka:* ostrzeżenie od 5 ps, `failed` od około 25 ps.

### Ochrona portów i filtry

<a id="z10"></a>**Z10 · Części niemontowane liczą się jak zamontowane.** [`decoupling.rs:63–68`](../../../crates/application/src/validate/emc/decoupling.rs#L63-L68) i [`io_filtering.rs:49`](../../../crates/application/src/validate/emc/io_filtering.rs#L49) nie patrzą na DNP. Jedyny kondensator lub TVS oznaczony DNP daje `passed`, a usunięty `failed`. `port-protection` i `converter-loop` robią to dobrze. Korekta do zarzutu: `esd-path` przechodzi także po usunięciu TVS, więc tam DNP najwyżej tworzy zbędne zgłoszenie. *Poprawka:* odfiltrować takie części raz, przy budowie modelu EMC.

<a id="z17"></a>**Z17 · Zwora 0 Ω w miejscu koralika jest filtrem.** Wystarczy oznaczenie `FB` ([`classify.rs:83–85`](../../../crates/application/src/validate/emc/classify.rs#L83-L85)). `FB1 = 0R` daje w `io-filtering` `passed`, ta sama część jako `R1 = 0R` ostrzeżenie; potwierdziła to moja próba. A dała wagę niską, B średnią. Przyjmuję średnią, bo [`results.md:34`](../../../dist/.skills/pcbcraft-certification/results.md#L34) sam poleca zostawić miejsce na koralik i na początek dać 0 Ω. *Poprawka:* odrzucać część o wartości poniżej 1 Ω.

<a id="z11"></a>**Z11 · Kondensator odsprzęgający zalicza się przy każdej wartości.** [`decoupling.rs:62–84`](../../../crates/application/src/validate/emc/decoupling.rs#L62-L84) przyjmuje 22 pF zamiast 100 nF, czyli 723 Ω zamiast 0,16 Ω przy 10 MHz. Bardziej realny jest drugi przypadek: 100 µF przy pinie i jedyne 100 nF 63–70 mm dalej też przechodzi, bo warunek małej wartości dotyczy całej szyny. *Poprawka:* zaliczać od 10 nF, a warunek `hfMaxUf` sprawdzać w pobliżu pinu.

<a id="z12"></a>**Z12 · Sam ferryt uchodzi za ochronę przed ESD.** [`port_protection.rs:286–287`](../../../crates/application/src/validate/emc/port_protection.rs#L286-L287) daje `passed` każdemu koralikowi w szereg. Symulacja przy 8 kV:

| Układ | Prąd szczytowy w układzie | Ładunek |
|---|---|---|
| Bez ochrony | 29,7 A | 1,16–1,27 µC |
| Koralik 120–2200 Ω | 16–26 A | bez zmian |
| Dla porównania HBM 2 kV | 1,33 A | 0,20 µC |

[TI SLAA530B, 2.3.1][slaa530]: małe elementy bierne SMD zwykle nie chronią przed bezpośrednim impulsem 8 kV. *Poprawka:* ostrzeżenie, gdy nie ma elementu do masy. W `io-filtering` ferryt może zostać.

<a id="z13"></a>**Z13 · Rezystor 10 Ω i 100 nF wystarcza w dowolnej kolejności.** [`port_protection.rs:236–257`](../../../crates/application/src/validate/emc/port_protection.rs#L236-L257) nie sprawdza, co jest pierwsze od strony złącza. Gdy kondensator stoi za rezystorem, 70–80 % ładunku przy 8 kV trafia w układ, a komentarz w kodzie mówi „the small rest”. Kondensator od strony złącza jest wyraźnie lepszy, zwłaszcza ze 100 Ω. Prąd szczytowy zależy mocno od układu (1,3–16,7 A), więc nie opieram na nim wniosku. Energia i tak spada około 4 razy, czyli filtr nie jest bezwartościowy. [TI SLAA530B, tab. 5-1][slaa530]: 39 Ω nie poprawiło odporności, 1 kΩ tak. *Poprawka:* uwaga o kolejności, poprawka komentarza.

### Symulacje i widmo

<a id="z05"></a>**Z05 · Harmoniczne bez tolerancji częstotliwości.** `harmonics_of` sprawdza dokładnie n·f z konfiguracji ([`comparison.rs:184–212`](../../../crates/domain/src/spectrum/comparison.rs#L184-L212), [`response.rs:84`](../../../crates/domain/src/circuit/response.rs#L84)). Przetwornica [TPS54331][tps54331] ma według karty 456–684 kHz, czyli ±20 %. Wpisane 500 kHz przy prawdziwych 485–490 kHz potrafi dać `passed` mimo pików 12 dB ponad limit. Próg z pierwotnego zarzutu (490 `failed`, 485 `passed`) jest przypadkowy i zależy od RBW oraz kroku śladu. W `FrequencyResponse` przy odchyleniu 4 % trzeba dobroci ponad 70, ale przy ±20 % wystarcza Q = 10. *Poprawka:* klucz `tolerance` i ocena najgorszej wartości w paśmie wokół każdej harmonicznej.

<a id="z46"></a>**Z46 · Trzy impulsy zamiast całej serii.** [`port_immunity.rs:340–355`](../../../crates/application/src/validate/port_immunity.rs#L340-L355) zalicza napięcie i energię po 3 z 75 impulsów. Wejście 24 V z diodą, obciążenie 5 mA, limit 36 V, seria 500 V ([moja próba](rozstrzygniecia/wyniki/proby.txt)):

| Kondensator | 3 impulsy | 75 impulsów, 100 kHz | 75 impulsów, 5 kHz |
|---|---|---|---|
| 2,2 µF | `passed` | 45 V, `failed` | `passed` |
| 1,1 µF (2,2 µF z `keeps: 0.5`) | `passed` | 61 V, `failed` | `passed` |

To wyjaśnia, dlaczego weryfikacje podały 43–45 V, a raport 009 podał 61 V: tam kondensator miał połowę pojemności. Powtarzanie 5 kHz stosuje [EN 301 489-1, 9.4.2][en301489], więc problem dotyczy głównie 100 kHz. Energia policzona z 3 impulsów jest zaniżona około 25–30 razy. *Poprawka:* energię mnożyć do 75 impulsów, a przy narastaniu policzyć całą serię; trwa to około sekundy.

<a id="z40"></a>**Z40 · Popularny stos sześciu warstw dostaje `failed`.** [`stackup.rs:46–68`](../../../crates/application/src/validate/emc/stackup.rs#L46-L68) odrzuca S/GND/S/S/+3V3/S. Ten układ jest często spotykany (ocena własna, bez źródła publicznego). Uwaga jest słuszna, bo stos jest gorszy od zalecanych; przesadny jest sam stan `failed`. *Poprawka:* ostrzeżenie, gdy każda z dwóch warstw ma z drugiej strony pełną płaszczyznę.

### Radio

<a id="z54"></a>**Z54 · Moc kilku torów nadawczych.** [`power.rs:86–124`](../../../crates/application/src/validate/radio_integration/power.rs#L86-L124) liczy jeden tor, a [`product.md:31`](../../../docs/user-guide/product.md#L31) nie mówi, czy `power` dotyczy toru, czy sumy. Dla 17 dBm na tor, dwóch torów i 2 dBi program podaje 19 dBm i `passed`. Według [EN 300 328, 5.4.2.2.1.2][en300328] wychodzi 22 dBm, a z zyskiem wiązki 25 dBm, przy limicie 20 dBm. *Poprawka:* zdanie w dokumentacji i w uwadze wyniku, że moc jest sumą torów, a zysk zawiera formowanie wiązki; później klucz `chains`.

<a id="niska"></a>
## Waga niska

### Widmo i limity

| | Ustalenie | Podstawa | Poprawka |
|---|---|---|---|
| <a id="z01"></a>Z01 | Zakres zaczynający się dokładnie na granicy pasm gubi niższy limit: 58 dBµV przy 5 MHz raz `failed`, raz `passed`. [`limit_line.rs:134–163`](../../../crates/domain/src/spectrum/limit_line.rs#L134-L163) | [47 CFR 15.107(a)][cfr]: na granicy obowiązuje niższy limit | Zachować pasmo skrócone do punktu |
| <a id="z02"></a>Z02 | Korekcja sondy między punktami jest pomijana. W zwykłym śladzie błąd to około 0,06 dB; liczy się tylko przy rzadkich punktach i stromym filtrze. [`spectrum_limits.rs:351–399`](../../../crates/application/src/validate/spectrum_limits.rs#L351-L399) | Próba A i B | Przy `swept` brać największą korekcję z odcinka |
| <a id="z03"></a>Z03 | Przy RBW większym niż częstotliwość podstawowa jedna próbka zalicza kilka harmonicznych. Częściowo: odczyt i tak ogranicza sąsiednie prążki do około 6 dB. [`comparison.rs:184–211`](../../../crates/domain/src/spectrum/comparison.rs#L184-L211) | [`SpectrumLimits.md:110–112`](../../../docs/user-guide/tests/SpectrumLimits.md#L110-L112) | Odrzucać RBW większe od podstawy |
| <a id="z04"></a>Z04 | Przeliczenie pasma nie obejmuje tonu leżącego tuż za końcem zakresu lub za stopniem limitu; działa w obie strony. Dla maksimum wewnątrz zakresu jest poprawne (P06). [`mod.rs:69–80`](../../../crates/domain/src/spectrum/mod.rs#L69-L80) | Rachunek dla filtru Gaussa: 2,65 dB wobec dozwolonych 1,58 dB | Punkty bliżej końca niż jedno RBW uznać za nierozstrzygnięte |
| <a id="z06"></a>Z06 | Ujemna rezerwa projektowa daje `passed` ponad limitem. [`harmonic_limits.rs:143–156`](../../../crates/application/src/validate/emc/harmonic_limits.rs#L143-L156) | [`EMCValidator.md:219`](../../../docs/user-guide/tests/EMCValidator.md#L219) | `minimum: 0` w schemacie |
| <a id="z68"></a>Z68 | Nie ma pytania o czas pomiaru, więc ślad może nie złapać emisji przerywanej | [`SpectrumLimits.md:84`](../../../docs/user-guide/tests/SpectrumLimits.md#L84) ostrzega tylko przed szybkim przemiataniem | Zdanie o „max hold” |

### Reguły geometryczne

| | Ustalenie | Podstawa | Poprawka |
|---|---|---|---|
| <a id="z22"></a>Z22 | Dwa i trzy niepołączone kawałki masy przechodzą bez uwagi. [`ground_plane.rs:110–125`](../../../crates/application/src/validate/emc/ground_plane.rs#L110-L125) | Próg `maxIslands` 3 jest opisany; brak połączenia zgłasza też DRC KiCada | Podać liczbę kawałków w uwadze |
| <a id="z23"></a>Z23 | Przelotka masy bez styku z płaszczyznami, a nawet `AGND`, zalicza `return-path`. [`returns.rs:162–197`](../../../crates/application/src/geometry/returns.rs#L162-L197) | [TI SPRACP4A, 2.4][spracp4a]: przelotka ma łączyć obie płaszczyzny | Liczyć tylko przelotki sieci wylanej na obu warstwach |
| <a id="z29"></a>Z29 | Ścieżka w wylewce tej samej sieci liczy się dwa razy: 80 mm² staje się 108 mm² i `failed`. [`switching_copper.rs:42–55`](../../../crates/application/src/validate/emc/switching_copper.rs#L42-L55) | Próba A i B | Pomijać odcinki leżące w wylewce |
| <a id="z30"></a>Z30 | Słowo „shield”, także w „Unshielded”, wyłącza cewkę z dwóch reguł. Wymaga ręcznego opisu: w 990 footprintach cewek KiCada słowa nie ma. [`classify.rs:128–134`](../../../crates/application/src/validate/emc/classify.rs#L128-L134) | Próba A i B | Sprawdzać tylko w `inductor-leakage`, bez „unshield” |
| <a id="z31"></a>Z31 | Ocena średniej impedancji: połowy 130 i 60 Ω przechodzą przy 90 Ω ± 10 %. Zakres jest w uwadze. [`pair_impedance.rs:286–368`](../../../crates/application/src/validate/emc/pair_impedance.rs#L286-L368) | [TI SLLA414A, 3.1][slla414a] nie rozstrzyga, czy chodzi o średnią | Ostrzegać, gdy odcinek poza tolerancją jest dłuższy niż próg krótkiej linii |
| <a id="z35"></a>Z35 | Próbkowanie co 2 mm: ta sama geometria po obrocie o 180° zmienia wynik. [`via_stitching.rs:104–139`](../../../crates/application/src/validate/emc/via_stitching.rs#L104-L139) | Próba A i B | Dodać wierzchołki wylewki |
| <a id="z36"></a>Z36 | Mierzona jest odległość miedzi od przelotki, a nie odstęp przelotek, więc dopuszczalna siatka to λ/14. Częściowo: źródło uznaje λ/10 za wystarczające | [JLCPCB][jlc] | Jedno zdanie w dokumentacji |
| <a id="z37"></a>Z37 | 500 MHz nie zmienia się przy radiu 2,4 GHz, a `passed` nie podaje częstotliwości. [`via_stitching.rs:32`](../../../crates/application/src/validate/emc/via_stitching.rs#L32) | λ/20 przy 2,45 GHz to około 3 mm | Podać częstotliwość i limit w uwadze |
| <a id="z38"></a>Z38 | Rezonans liczony także dla płaszczyzn, które się nie pokrywają. [`cavity.rs:27–75`](../../../crates/application/src/validate/emc/cavity.rs#L27-L75) | Próba A i B | Liczyć z części wspólnej |
| <a id="z39"></a>Z39 | Prostokąt równoległy do osi: płytka obrócona o 30° ma 993 zamiast 1191 MHz. [`cavity.rs:32–33`](../../../crates/application/src/validate/emc/cavity.rs#L32-L33) | Próba A i B | Najmniejszy prostokąt opisany albo uwaga |
| <a id="z42"></a>Z42 | Zegar może leżeć 0,6 mm od krawędzi. Częściowo: większe odstępy to też reguły praktyczne. [`board_edge.rs:36`](../../../crates/application/src/validate/emc/board_edge.rs#L36) | [TI SPRACP4A, 2.6][spracp4a]: 2,3 mm dla szybkich par | Ostrzeżenie dla zegarów poniżej 2,3 mm, podać pochodzenie progu |
| <a id="z43"></a>Z43 | Wpis kwarcu w `product.frequencies` nie włącza reguł zegara, choć instrukcja to obiecuje. [`clock_routing.rs:124–131`](../../../crates/application/src/validate/emc/clock_routing.rs#L124-L131) | [`settings.md:70`](../../../dist/.skills/pcbcraft-certification/settings.md#L70) | Przenieść wpis na sieci kwarcu |
| <a id="z63"></a>Z63 | Progi 5, 8, 15 i 25 mm nie mają podanego pochodzenia. Częściowo: `return-path` ma uzasadnienie, a rozbieżność 25 i 10 mm jest nazwana wprost | `emc-design.md` | Dopisać „reguła praktyczna, nie z normy” |
| <a id="z64"></a>Z64 | `esd-path` ostrzega przy jednej przelotce obok zacisku. Częściowo: tylko na dwóch warstwach, dwie przelotki wystarczą | Próba A i B | Rada w komunikacie |
| <a id="z65"></a>Z65 | Wysokość liczona do następnej warstwy, także gdy nie jest płaszczyzną. Taki stos dostaje już `failed` w `stackup` | [`model.rs`](../../../crates/application/src/validate/emc/model.rs) | Liczyć do najbliższej płaszczyzny |
| <a id="n01"></a>N01 | Nowy, z weryfikacji A: przelotka dokładnie w środku pola zacisku liczy się dwa razy i ostrzeżenie znika. Potwierdziłem: przesunięcie o 0,1 mm zmienia `passed` na ostrzeżenie. [`esd_path.rs:160–188`](../../../crates/application/src/validate/emc/esd_path.rs#L160-L188) | [Moja próba](rozstrzygniecia/wyniki/proby.txt) | Nie liczyć pola z przelotką w środku drugi raz |

### Porty, obwody i odporność

| | Ustalenie | Podstawa | Poprawka |
|---|---|---|---|
| <a id="z14"></a>Z14 | Rezystor do sieci o nazwie zasilania wystarcza, także gdy na szynie nie ma kondensatora. [`port_protection.rs:245–255`](../../../crates/application/src/validate/emc/port_protection.rs#L245-L255) | [`EMCValidator.md:201`](../../../docs/user-guide/tests/EMCValidator.md#L201) żąda 100 nF | Sprawdzać pojemność szyny |
| <a id="z15"></a>Z15 | Nieczytelna wartość kondensatora za rezystorem daje `passed` bez uwagi. [`port_protection.rs:236–255`](../../../crates/application/src/validate/emc/port_protection.rs#L236-L255) | Próba A i B | Ostrzeżenie z nazwą części |
| <a id="z16"></a>Z16 | Zamiana oznaczeń dwóch równoległych rezystorów zmienia wynik. [`port_protection.rs:262–297`](../../../crates/application/src/validate/emc/port_protection.rs#L262-L297) | Próba A i B | Zapamiętywać sieć razem z drogą |
| <a id="z18"></a>Z18 | Ekran jest „uziemiony” przez dowolną część z polem masy, także sam 1 MΩ lub kondensator DNP. [`port_protection.rs:356–375`](../../../crates/application/src/validate/emc/port_protection.rs#L356-L375) | Próba A i B | Wymagać części zamontowanej i małej impedancji |
| <a id="z19"></a>Z19 | Bez `product.ports` wynik to zielony `passed`, choć niczego nie oceniono. Uwaga mówi to wprost. [`port_protection.rs:119–133`](../../../crates/application/src/validate/emc/port_protection.rs#L119-L133) | [`EMCValidator.md:201`](../../../docs/user-guide/tests/EMCValidator.md#L201) | Stan `skipped` |
| <a id="z44"></a>Z44 | Wąski rezonans wypada między punktami. Błąd to 10·log₁₀(1+(0,0115·Q)²): 0,2 dB przy Q = 20, 1,2 dB przy 50, 6 dB przy 150. Filtry zasilania mają zwykle Q 5–20. [`response.rs:82–111`](../../../crates/domain/src/circuit/response.rs#L82-L111) | [`FrequencyResponse.md:48`](../../../docs/user-guide/tests/FrequencyResponse.md#L48) uprzedza o tym | Liczyć dokładnie w częstotliwościach harmonicznych |
| <a id="z45"></a>Z45 | Prąd 8/20 µs jest podany dla 2, 12 i 42 Ω, a dotyczy tylko 2 Ω. Model jest poprawny. [`PortImmunity.md:50`](../../../docs/user-guide/tests/PortImmunity.md#L50) | [IEC 61000-4-5:2014][iec45]: 2,5/25 µs dla 12 Ω, 1,3/13 µs dla 42 Ω | Poprawić zdanie |
| <a id="z47"></a>Z47 | Uwaga „and further in a whole burst” pojawia się także po całej serii. [`port_immunity.rs:454`](../../../crates/application/src/validate/port_immunity.rs#L454) | Próba A i B | Pominąć przy 75 impulsach |
| <a id="z48"></a>Z48 | Udar związany tylko z kablem ponad 30 m. Częściowo, patrz [rozstrzygnięcia](#rozstrzygniecia). [`port_protection.rs:46–49`](../../../crates/application/src/validate/emc/port_protection.rs#L46-L49) | [6-1][is61] i [6-2][is62], wyd. 2005; [EN 301 489-1, 9.8][en301489] | Klucz `outdoors`, uwaga o portach DC |
| <a id="z49"></a>Z49 | Brak impulsu 10/700 µs. Dotyczy tylko symetrycznych linii telekomunikacyjnych na zewnątrz. [`disturbance.rs:217–232`](../../../crates/domain/src/circuit/disturbance.rs#L217-L232) | [EN 301 489-1, 9.8.2.1][en301489] | Zdanie w `tests.md` |
| <a id="z50"></a>Z50 | Energia TVS jako moc razy 20 µs. Częściowo: dla 8/20 µs zawyża o 11–25 %, dla kształtu wykładniczego zaniża. Zarzut dwukrotnego błędu był przesadzony. [`tests.md:40–45`](../../../dist/.skills/pcbcraft-certification/tests.md#L40-L45) | Całka z kształtu impulsu: 17,5 µs razy szczyt | Mnożnik 0,8 dla karty z mocą 8/20 |
| <a id="z59"></a>Z59 | Program nie wspomina o zaburzeniach RF na kablach. Częściowo: dokumentacja i skille wspominają | [EN 301 489-1, 9.5][en301489] | Dopisać do uwagi `port-protection` |
| <a id="z60"></a>Z60 | Nie ma szacowania emisji kabla. Z samej płytki nie da się go wiarygodnie wyliczyć, a dokumentacja podaje gotowy rachunek | `emc-design.md` | Opcjonalna uwaga |
| <a id="z62"></a>Z62 | Seria impulsów działa na jedną linię, a klamra na cały kabel. [`disturbance.rs`](../../../crates/domain/src/circuit/disturbance.rs) | [IEC 61000-4-4, wyd. 2004, 6.3][iec44]: klamra obejmuje cały kabel | Zdanie w dokumentacji |
| <a id="z66"></a>Z66 | Zapad DC to zwarcie; norma zna też przerwę. Dokumentacja podaje obejście z diodą | [`PortImmunity.md:48`](../../../docs/user-guide/tests/PortImmunity.md#L48) | Opcja `open: true` |
| <a id="z67"></a>Z67 | Domyślne 100 pF klamry to dolny koniec zakresu, ale dokumentacja to mówi | [IEC 61000-4-4, wyd. 2004, 6.3][iec44]: 100–1000 pF | Zalecić drugi przebieg z 1 nF |

### Radio i dokumentacja

| | Ustalenie | Podstawa | Poprawka |
|---|---|---|---|
| <a id="z51"></a>Z51 | Wzór pola dalekiego od λ/2π. Częściowo: niebezpieczny tylko dla małej anteny bliżej niż 4–5 cm (pole E do 2,4 raza w 2 cm); dla dużej anteny jest ostrożny. [`radio.rs:19–44`](../../../crates/domain/src/radio.rs#L19-L44) | [ITU-R BS.1698-1][bs1698]; [FCC OET 65][oet65] | Bez werdyktu poniżej λ/2 |
| <a id="z52"></a>Z52 | Nadajniki oceniane osobno. Realne 20 i 23 dBm w 20 cm to razem 6 % limitu, a uwaga mówi o sumowaniu. [`power.rs:208–269`](../../../crates/application/src/validate/radio_integration/power.rs#L208-L269) | [1999/519/WE, zał. IV][z1999] | Wiersz z sumą udziałów |
| <a id="z53"></a>Z53 | Różne obrysy stref po obu stronach, a nawet inna kolejność wierzchołków, wyłączają jedną stronę. DRC KiCada to łapie. [`antenna.rs:169–222`](../../../crates/application/src/validate/radio_integration/antenna.rs#L169-L222) | 2 z 87 footprintów RF KiCada mają różne strefy | Brać wszystkie strefy, które się nakładają |
| <a id="z56"></a>Z56 | Zdanie „5 MHz with 1 ns edges is worse than 50 MHz with 4 ns” jest odwrotne o 2–20 dB. [`emc-design.md:18`](../../../dist/.skills/pcbcraft/knowledge/emc-design.md#L18) | Widmo trapezu, policzone przez A i B | „The edge decides how high the spectrum reaches, the clock how strong each line is” |
| <a id="z57"></a>Z57 | Cytowane jest starsze wydanie IEC 61000-4-2. Częściowo: to nie błąd, bo odwołują się do niego normy zharmonizowane. [`tests.md:33`](../../../dist/.skills/pcbcraft-certification/tests.md#L33) | [EN 301 489-1, rozdz. 2][en301489] | Zdanie o nowszym wydaniu |
| <a id="z58"></a>Z58 | Brak EN 50566 (urządzenia noszone) i EN 50360 (przy uchu). [`compliance-eu.md:62`](../../../dist/.skills/pcbcraft/knowledge/compliance-eu.md#L62) | [Decyzja (UE) 2026/2003][d2003] | Dopisać obie normy |

<a id="obalone"></a>
## Obalone

<a id="z55"></a>**Z55 · Gęstość widmowa mocy.** Zarzut mówił, że porównanie pojedynczych punktów łamie normę. [EN 300 328, 5.4.3.2.1][en300328] dopuszcza dwie drogi, a opcja 2 to właśnie najwyższy punkt śladu z detektorem RMS i RBW 1 MHz. Przy węższym RBW program odmawia werdyktu. Zostaje drobna uwaga: przykład w [`SpectrumLimits.md:110`](../../../docs/user-guide/tests/SpectrumLimits.md#L110) mógłby wymienić detektor RMS.

<a id="rozstrzygniecia"></a>
## Gdzie weryfikacje się różniły

Werdykty A i B różniły się w 9 punktach na 85, w większości o stopień („potwierdzony” wobec „częściowo”). Rozstrzygnięcia, które coś zmieniają:

| | A | B | Przyjęte | Dlaczego |
|---|---|---|---|---|
| Z26 | średnia | wysoka | **wysoka** | Błąd w obie strony, na zwykłych nazwach |
| Z33 | niska | wysoka | **średnia** | Własny rachunek z podziałem na warstwy: status zmienia się w 3 parach z 7 |
| Z32 | niska | średnia | **średnia** | Nierówna liczba przelotek we wszystkich 7 zgłoszonych parach |
| Z17 | niska | średnia | **średnia** | Własne instrukcje programu prowadzą do tego układu |
| Z41 | niska | średnia | **średnia** | Ten sam mechanizm co N02; `return-path` przechodzi bez miedzi pod przelotką |
| Z61 | niska | średnia | **średnia** | Ukrywa przeoczenia Z26–Z28 |
| Z08 | średnia | niska | **średnia** | Od sześciu warstw dotyczy większości szybkich ścieżek |
| Z22 | niska | średnia | **niska** | Rozłączenie zgłasza DRC, a szczelinę pod ścieżką obejmuje Z20 |
| Z48 | niska | średnia | **niska** | To tylko zdanie w uwadze; program niczego na tej podstawie nie ocenia |
| Z55 | obalony | częściowo | **obalony** | Porównanie zgadza się z opcją 2 normy |

**Z48 w szczegółach.** Żadna z weryfikacji nie dotarła do tabel. Otworzyłem je w wydaniach z 2005 roku:

| Port | Norma domowa 61000-6-1 | Norma przemysłowa 61000-6-2 |
|---|---|---|
| Sygnałowy | bez udaru | ±1 kV do ziemi, tylko kable ponad 30 m |
| DC | ±0,5 kV, bez warunku długości | ±0,5 kV, bez warunku długości |

Porty DC mają wyjątki, m.in. dla baterii i zasilacza sieciowego, a port niepodłączany do sieci rozdzielczej DC liczy się jak sygnałowy. Próg 30 m jest więc dobry dla linii sygnałowych w budynku, a zły dla portów DC i linii wychodzących na zewnątrz. Tabel z wydań 2016 nie widziałem.

## Co zmienia się wobec wcześniejszych raportów

- **007:** upadła część R4 o gęstości widmowej, a R1 i C6 mają węższy zakres. Zmienia się też kolejność. Raport stawiał na początku S1–S5 i C1. Są prawdziwe, lecz w zwykłym użyciu rzadkie, więc mają wagę niską.
- **008:** żaden punkt nie upadł w całości. F11 (odstęp przelotek) i F05 (kondensator) mają węższy zakres, niż podawał raport.
- **009:** jako jedyny znalazł Z25, Z26 i Z27. Przykład do Z46 nie podawał, że kondensator liczono z połową pojemności.
- **Moje wcześniejsze porównanie 007 z 008** wymaga trzech poprawek. F11 nazwałem błędnym, a jest częściowo słuszny. Błąd pola dalekiego podałem jako najwyżej około 3 dB, a pole E bardzo blisko małej anteny bywa większe 2,4 raza. Błąd z Z50 wynosi 11–25 %, a nie równo 15 %.

<a id="poprawne"></a>
## Co jest policzone poprawnie

| | Wynik obu weryfikacji |
|---|---|
| P01–P03 | Przebiegi ESD, serii impulsów i udaru oraz sieci sprzęgające |
| P04, P05 | Jednostki poziomów i porządek detektorów |
| P06 | **Częściowo.** Granice przeliczenia pasma są poprawne dla maksimum wewnątrz ocenianego zakresu, ale nie przy jego końcu i stopniu limitu (Z04) |
| P07 | Interpolacja limitu i wykrywanie luk |
| P08, P09 | λ/20 i wzór rezonansu dla pełnego prostokąta |
| P10 | 5,5 i 7 ps/mm; wartość dla warstw zewnętrznych jest niższa od rzeczywistej o 3–10 % |
| P11 | **Częściowo.** 0,7 nH/mm pasuje do przelotki i do 1,5 mm nad masą, a przy 0,2 mm jest około dwa razy za duże. Wartość 1 nH/mm pętli jest zawyżona 2–3 razy, czyli ostrożna |
| P12 | Impedancja par i indukcyjność: zgodność w granicach 4,5 % i 9 % |
| P13, P14 | EIRP jednego toru, gęstość mocy, poziomy 1999/519/WE, ładunek ESD |
| P15 | Stan prawny RED na 18.12.2026; wykaz norm pod dyrektywą EMC widziano tylko w stanie z 19.9.2022 |
| P16 | Wartość skuteczna i energia przebiegu |
| P17 | Kryterium linii długiej. 15 mm dla USB to jedna szósta zbocza 500 ps, co dokumentacja mówi wprost |

## Czego ten raport nie rozstrzyga

- **Nie było pomiarów w laboratorium.** Dowody to kod, próby programu, symulacje i rachunki.
- **Weryfikacje nie były ślepe.** Obie dostały listę z miejscami w kodzie i liczbami, więc potwierdzają zarzuty, a nie odkrywają ich na nowo. Listę ułożyłem ja, a wszystkie prace wykonał ten sam rodzaj modelu, więc wspólny błąd jest możliwy.
- **Raport 008 był mniej niezależny.** Jego autor czytał wcześniejsze notatki krytyczne, które obejmowały F05, F08, F11 i F14.
- **Normy płatne.** Tabel IEC 61000-6-1 i 6-2 z 2016 roku, tekstu IEC 61000-4-29 i CISPR 16 nikt nie widział. Weryfikacje nie dotarły też do not ADI AN-333 i AN-136, Keysight AN 150 ani zalecenia ITU-T K.91, więc nie opieram na nich żadnego wniosku.
- **Z40** nie ma źródła publicznego.
- **Częstość błędów** oceniono na publicznych płytkach demonstracyjnych KiCada, a nie na płytkach użytkowników.

## Wszystkie punkty

Raporty: S, L, C, R = 007; F = 008; T = 009; „podejrzenie” i „brak” to wzmianki poza numerowanymi punktami. Skróty: potw. = potwierdzony, część. = częściowo.

| Punkt | Temat | Skąd | A | B | Przyjęte |
|---|---|---|---|---|---|
| [Z01](#z01) | Limit na granicy pasm po przycięciu zakresu | S1 | potw., niska | potw., niska | potw., niska |
| [Z02](#z02) | Korekcja między punktami śladu | S2 | potw., niska | potw., niska | potw., niska |
| [Z03](#z03) | Jedna próbka dla kilku harmonicznych | S3 | część., niska | potw., niska | część., niska |
| [Z04](#z04) | Ton tuż za końcem zakresu | S4 | potw., niska | potw., niska | potw., niska |
| [Z05](#z05) | Brak tolerancji częstotliwości | T13 | potw., średnia | część., średnia | część., średnia |
| [Z06](#z06) | Ujemna rezerwa | S5 | potw., niska | potw., niska | potw., niska |
| [Z07](#z07) | Krótkie odcinki w `crosstalk` | L1, F07, T06 | potw., średnia | potw., średnia | potw., średnia |
| [Z08](#z08) | Warstwy wewnętrzne w `crosstalk` | F07 | potw., średnia | potw., niska | potw., średnia |
| [Z09](#z09) | Próg 2W na dwóch warstwach | F06, T11 | część., średnia | potw., średnia | część., średnia |
| [Z10](#z10) | Części niemontowane | L3, F03, T08 | potw., średnia | część., średnia | część., średnia |
| [Z11](#z11) | Wartość kondensatora odsprzęgającego | F12 | potw., średnia | potw., średnia | potw., średnia |
| [Z12](#z12) | Sam ferryt jako ochrona ESD | F01, T12 | potw., średnia | potw., średnia | potw., średnia |
| [Z13](#z13) | Kolejność R i C | F02 | potw., średnia | część., średnia | część., średnia |
| [Z14](#z14) | Rezystor do szyny bez kondensatora | L4, F02 | potw., niska | potw., niska | potw., niska |
| [Z15](#z15) | Nieczytelna wartość kondensatora | T14 | potw., niska | potw., niska | potw., niska |
| [Z16](#z16) | Kolejność odwiedzania części | L4 | potw., niska | potw., niska | potw., niska |
| [Z17](#z17) | `FB` o wartości 0 Ω | T09 | potw., niska | potw., średnia | potw., średnia |
| [Z18](#z18) | Uziemienie ekranu | T09 | potw., niska | potw., niska | potw., niska |
| [Z19](#z19) | `passed` bez danych o portach | F15 | potw., niska | potw., niska | potw., niska |
| [Z20](#z20) | Masa pod zegarem na dwóch warstwach | F04, T07 | potw., wysoka | potw., wysoka | potw., wysoka |
| [Z21](#z21) | Szczelina poza zegarami na zewnątrz | T07 | potw., średnia | potw., średnia | potw., średnia |
| [Z22](#z22) | Niepołączone kawałki masy | F04 | potw., niska | potw., średnia | potw., niska |
| [Z23](#z23) | Przelotka bez styku z płaszczyzną | L5 | potw., niska | potw., niska | potw., niska |
| [Z24](#z24) | Zmiana odniesienia masa–zasilanie | F05, T01 | potw., wysoka | potw., wysoka | potw., wysoka |
| [Z25](#z25) | Bliższa płaszczyzna | T03 | potw., średnia | potw., średnia | potw., średnia |
| [Z26](#z26) | Napięcie w nazwie sygnału | T02 | potw., średnia | potw., wysoka | potw., wysoka |
| [Z27](#z27) | Nazwy zegarów i par | T05 | potw., średnia | potw., średnia | potw., średnia |
| [Z28](#z28) | Nazwy węzła przełączającego | F13, T10 | potw., średnia | potw., średnia | potw., średnia |
| [Z29](#z29) | Miedź liczona dwa razy | L6, T10 | potw., niska | potw., niska | potw., niska |
| [Z30](#z30) | Słowo „shield” | L2 | potw., niska | potw., niska | potw., niska |
| [Z31](#z31) | Średnia impedancja | L7, T16 | potw., niska | potw., niska | potw., niska |
| [Z32](#z32) | Przelotki w różnicy długości | L9 | potw., niska | potw., średnia | potw., średnia |
| [Z33](#z33) | Suma miedzi zamiast drogi | T15 | potw., niska | potw., wysoka | potw., średnia |
| [Z34](#z34) | Próg HDMI 5 ps | F17 | potw., średnia | potw., średnia | potw., średnia |
| [Z35](#z35) | Siatka próbek 2 mm | L10 | potw., niska | potw., niska | potw., niska |
| [Z36](#z36) | Odległość wobec odstępu przelotek | F11, T18 | część., niska | część., niska | część., niska |
| [Z37](#z37) | 500 MHz przy radiu 2,4 GHz | F11 | potw., niska | potw., niska | potw., niska |
| [Z38](#z38) | Rezonans bez pokrycia płaszczyzn | L8 | potw., niska | potw., niska | potw., niska |
| [Z39](#z39) | Obrócona płytka | T19 | potw., niska | potw., niska | potw., niska |
| [Z40](#z40) | Stos S/GND/S/S/+3V3/S | F08 | potw., średnia | potw., średnia | potw., średnia |
| [Z41](#z41) | Płaszczyzna od 25 % | F08 | potw., niska | potw., średnia | potw., średnia |
| [Z42](#z42) | Zegar przy krawędzi | F14 | potw., niska | część., niska | część., niska |
| [Z43](#z43) | Wpis kwarcu | F16 | potw., niska | potw., niska | potw., niska |
| [Z44](#z44) | Wąski rezonans między punktami | C1, T17 | potw., niska | potw., niska | potw., niska |
| [Z45](#z45) | Opis prądu 8/20 µs | C2, F18 | potw., niska | potw., niska | potw., niska |
| [Z46](#z46) | Trzy impulsy z 75 | C3, T04 | część., średnia | potw., średnia | potw., średnia |
| [Z47](#z47) | Zbędna uwaga o serii | T21 | potw., niska | potw., niska | potw., niska |
| [Z48](#z48) | Udar i kabel 30 m | C5, F09, T21 | część., niska | część., średnia | część., niska |
| [Z49](#z49) | Impuls 10/700 µs | C5 | potw., niska | potw., niska | potw., niska |
| [Z50](#z50) | Energia TVS | C6 | część., niska | część., niska | część., niska |
| [Z51](#z51) | Pole dalekie od λ/2π | R1 | część., niska | część., niska | część., niska |
| [Z52](#z52) | Dwa nadajniki naraz | R2, T20 | potw., niska | potw., niska | potw., niska |
| [Z53](#z53) | Strefy anteny po obu stronach | R3 | potw., niska | potw., niska | potw., niska |
| [Z54](#z54) | Kilka torów nadawczych | F10, R4 | potw., średnia | potw., średnia | potw., średnia |
| [Z55](#z55) | Gęstość widmowa mocy | R4 | obalony | część., niska | obalony |
| [Z56](#z56) | Zdanie o zboczach | T21 | potw., niska | potw., niska | potw., niska |
| [Z57](#z57) | Wydania norm | F19 | część., niska | część., – | część., niska |
| [Z58](#z58) | EN 50566 i EN 50360 | T21 | potw., niska | potw., niska | potw., niska |
| [Z59](#z59) | Zaburzenia RF na kablach | brak w 008 i 009 | część., niska | część., niska | część., niska |
| [Z60](#z60) | Emisja kabla | brak w 008 | potw., niska | potw., – | potw., niska |
| [Z61](#z61) | Ile obiektów rozpoznano | brak w 009 | część., niska | część., średnia | część., średnia |
| [Z62](#z62) | Klamra na cały kabel | brak w 008 | potw., niska | potw., niska | potw., niska |
| [Z63](#z63) | Pochodzenie progów | podejrzenie 008 | część., niska | część., niska | część., niska |
| [Z64](#z64) | Jedna przelotka przy zacisku | podejrzenie 008 | część., niska | część., niska | część., niska |
| [Z65](#z65) | Wysokość dielektryka | podejrzenie 008 | potw., niska | potw., niska | potw., niska |
| [Z66](#z66) | Zapad DC jako przerwa | podejrzenie 008 | potw., niska | potw., niska | potw., niska |
| [Z67](#z67) | 100 pF klamry | podejrzenie 008 | potw., niska | potw., – | potw., niska |
| [Z68](#z68) | Czas pomiaru | podejrzenie 009 | potw., niska | potw., niska | potw., niska |
| [N01](#n01) | Przelotka w środku pola zacisku | weryfikacja A | znalazła | nie sprawdzała | potw., niska |
| [N02](#n02) | Sumowanie wylewek różnych sieci | weryfikacja B | nie sprawdzała | znalazła | potw., średnia |

[scaa082a]: https://www.ti.com/lit/an/scaa082a/scaa082a.pdf
[spracp4a]: https://www.ti.com/lit/an/spracp4a/spracp4a.pdf
[slaae45]: https://www.ti.com/lit/an/slaae45/slaae45.pdf
[slla414a]: https://www.ti.com/lit/an/slla414a/slla414a.pdf
[slaa530]: https://www.ti.com/lit/pdf/slaa530
[hdmi]: https://e2e.ti.com/cfs-file/__key/communityserver-discussions-components-files/138/4812.Texas-Instruments-HDMI-Design-Guide.pdf
[tps54331]: https://www.ti.com/lit/ds/symlink/tps54331.pdf
[en300328]: https://www.etsi.org/deliver/etsi_en/300300_300399/300328/02.02.02_60/en_300328v020202p.pdf
[en301489]: https://www.etsi.org/deliver/etsi_en/301400_301499/30148901/02.02.03_60/en_30148901v020203p.pdf
[cfr]: https://www.law.cornell.edu/cfr/text/47/15.107
[jlc]: https://jlcpcb.com/blog/via-stitching-in-pcb-design
[iec45]: https://www.itu.int/en/ITU-D/Technology/Documents/Events2016/CI_Training_ARB_Tunis_April16/Session8/IEC_61000-4-5_2014.pdf
[iec44]: https://law.resource.org/pub/in/bis/S04/is.14700.4.4.2008.pdf
[is61]: https://law.resource.org/pub/in/bis/S04/is.14700.6.1.2008.pdf
[is62]: https://law.resource.org/pub/in/bis/S04/is.14700.6.2.2008.pdf
[bs1698]: https://www.itu.int/dms_pubrec/itu-r/rec/bs/R-REC-BS.1698-1-202305-I%21%21PDF-E.pdf
[oet65]: https://transition.fcc.gov/Bureaus/Engineering_Technology/Documents/bulletins/oet65/oet65.pdf
[z1999]: https://www.boe.es/doue/1999/199/L00059-00070.pdf
[d2003]: https://www.boe.es/doue/2026/2003/L00001-00005.pdf
