# Niezależny przegląd merytoryczny sprawdzania EMC i RED w pcbcraft (2)

Oceniany stan: commit `578ff04`. Data: 2026-12-31. Miejsca w kodzie podano względem katalogu repozytorium, numery linii są z tego commita.

## Podsumowanie

Wzory, przeliczenia i przebiegi zaburzeń są w zdecydowanej większości poprawne: przeliczyłem je sam i zgadzają się (tabela „Sprawdzone i poprawne”). Najmocniejszą częścią jest `SpectrumLimits`: detektory, pasma pomiarowe, schodki limitu i luki w przebiegu rozstrzyga ostrożnie i dobrze. `RadioIntegration` liczy poprawnie i jasno mówi, czego nie sprawdza.

Słabe są reguły geometryczne EMCValidatora, i to w dwóch miejscach: w **rozpoznawaniu roli sieci po nazwie** oraz w **modelu drogi powrotu prądu**. Oba dają fałszywy PASS bez żadnej uwagi.

| Id | Waga | Pewność | Ustalenie |
|---|---|---|---|
| T01 | wysoka | uruchomienie, rachunek | `return-path` zalicza przejście masa → zasilanie, gdy obok jest przelotka masy, a odrzuca poprawną naprawę kondensatorem |
| T02 | wysoka | uruchomienie | Sygnał z napięciem w nazwie (`SPI_CLK_3V3`) jest brany za zasilanie: trzy reguły milkną, a `decoupling` zgłasza fałszywe błędy |
| T03 | średnia | uruchomienie, rachunek | W stosie sześciu warstw `return-path` nie patrzy, która płaszczyzna jest bliżej |
| T04 | średnia | uruchomienie | `PortImmunity` ocenia 3 z 75 impulsów serii: PASS przy 27 V, a cała seria daje 61 V |
| T05 | średnia | uruchomienie | Zegary i pary o zwykłych nazwach (`SPICLK`, `U1D+`, `CANH`) są pomijane bez uwagi |
| T06 | średnia | uruchomienie | `crosstalk` zależy od podziału ścieżki na odcinki; na 17 płytkach publicznych gubi 14,5 % odcinków równoległych |
| T07 | średnia | uruchomienie | Szczelina w masie pod szybką ścieżką nie jest zgłaszana na dwóch warstwach, dla sieci innych niż zegar i na warstwach wewnętrznych |
| T08 | średnia | uruchomienie | Elementy nieobsadzone (DNP) liczą się jako ochrona i odsprzęganie w trzech regułach |
| T09 | średnia | uruchomienie | Zworka `FB1 = 0R` liczy się jako filtr; ekran „uziemiony” przez 1 MΩ też przechodzi |
| T10 | średnia | uruchomienie | `switching-copper` nie widzi `VSW`, `3V3_SW`, `Net-(L1-Pad1)`, a miedź ścieżki w strefie liczy dwa razy |
| T11 | średnia | rachunek, uruchomienie | Na dwóch warstwach reguła 3W dopuszcza sprzężenie Lm/L = 0,44 zamiast 0,05–0,07 |
| T12 | średnia | symulacja | Sam koralik ferrytowy „wystarcza” na ESD, a prąd w układ spada tylko z 29,7 A do 16,6–22,3 A |
| T13 | średnia | uruchomienie | `harmonics_of` z częstotliwością katalogową omija przekroczenie o 12 dB już przy odchyłce −3 % |
| T14 | niska | uruchomienie | `port-protection`: rezystor i kondensator o nieczytelnej wartości dają PASS |
| T15 | niska | uruchomienie | `diff-pair-skew` sumuje całą miedź sieci: odgałęzienie 6 mm daje fałszywe 33 ps albo ukrywa prawdziwe |
| T16 | niska | uruchomienie | `pair-impedance` ocenia średnią: 72 Ω i 114 Ω po połowie to PASS 92,8 Ω |
| T17 | niska | uruchomienie, rachunek | `FrequencyResponse`: szczyt o dobroci 100 zaniżony do 3 dB, a wynik zależy od `from` |
| T18 | niska | uruchomienie | `via-stitching` ogranicza odległość do przelotki, a nie odstęp przelotek |
| T19 | niska | uruchomienie | `cavity-resonance` liczy z prostokąta opisanego: płytka obrócona o 30° ma 993 zamiast 1191 MHz |
| T20 | niska | uruchomienie, rachunek | `exposure-distance` daje PASS, gdy suma dwóch nadajników to 160 % limitu |
| T21 | niska | rachunek, lektura | Nieścisłości w dokumentacji i komunikatach (4 pozycje) |

## Metoda i zakres

- **Kolejność:** źródła, kod z testami, własny rachunek i uruchomienie. Własna kopia commita, zbudowana w wersji release. Narzędzia: kicad-cli 10.0.9, ngspice 47, Elmer, Python z numpy.
- **Odtworzenia** są na płytkach z własnego generatora (`skrypty/kibo.py`) i na 17 publicznych projektach demonstracyjnych KiCada. Skrypty są w `skrypty/`, ich wyniki w `wyniki/` pod tą samą nazwą. Ścieżki na początku skryptów wskazują katalog roboczy, który usunięto: program i katalog podaje się zmiennymi `PCBCRAFT` i `WORK`.
- **Przeczytane w całości:** 18 reguł EMC, `radio_integration`, `radio.rs`, `port_immunity.rs`, `frequency_response.rs`, `spectrum_limits.rs`, `domain/src/circuit` i `application/src/circuit` poza `rawfile.rs` i `raw.rs`, `domain/src/spectrum`, `product.rs`, `config.rs`, `geometry/{planes,returns}.rs`, `field/{cut,plate}.rs`, `field/{impedance,inductance}.rs`, `stackup/{line,mod}.rs`, `stackup/calculate.rs` oraz dokumentacja i umiejętności z zakresu.

**Czego nie sprawdzono:**

- `domain/src/field/` poza `cut` i `plate` (cegły, ciepło, openEMS, fale), `application/src/field/{current,heat,raw,waves,width,mod}.rs`, `stackup/{list,offer}.rs`, `geometry/pours.rs`, `domain/src/circuit/rawfile.rs`, `application/src/circuit/raw.rs`, `ARCHITECTURE.md`.
- Treści testów jednostkowych: przejrzałem nazwy wszystkich, a w całości tylko testy `return_path` i `via_stitching`.
- `domain/src/net/roles.rs` sprawdziłem zachowaniem na około 40 nazwach, a nie pełną listą słów.
- Fragmentu `compliance-eu.md` o RoHS, bateriach, CRA i opakowaniach.
- Pomiarów: żaden wniosek nie był porównany z laboratorium.

## Ustalenia

### T01. `return-path`: przelotka masy nie łączy masy z zasilaniem (wysoka)

**Miejsce.** `crates/application/src/geometry/returns.rs:22` i `:57–62`: płaszczyzną jest wylewka masy **lub zasilania**. `returns.rs:71–83`: rozpoznana jest zmiana płaszczyzny. `returns.rs:162` i `:181`: ratunkiem jest jednak zawsze i tylko przelotka **masy**. `emc/return_path.rs:64` i `:152`: komunikat radzi „a GND via fits at …”.

**Odtworzenie** (`r01_return_path`), typowy stos F / GND / +3V3 / B, `SPI_CLK` przechodzi z F na B:

| Przypadek | Wynik | Powinno być |
|---|---|---|
| Przelotka GND 0,8 mm obok, na całej płytce ani jednego kondensatora | PASS, zielone wszystkie 17 wykonanych podtestów | uwaga |
| 100 nF między +3V3 a GND tuż obok, jego przelotka masy 1,56 mm dalej | **FAIL**, „a GND via fits at 20.00,19.20” | PASS |
| GND / GND i przelotka masy obok | PASS | PASS |

**Rachunek** (`c01_plane_change`, model wnękowy, płaszczyzny 60 × 40 mm co 1,065 mm, 88 pF): prąd powrotny między płaszczyznami napotyka 60 Ω przy 30 MHz i 17,6 Ω przy 100 MHz, a z kondensatorem 1,2 mm obok 0,29 Ω i 1,0 Ω. Przelotka masy niczego tu nie zmienia, bo nie dotyka płaszczyzny +3V3. *Wrażliwość:* powyżej około 250 MHz sam kondensator też już nie pomaga (300 MHz: 7,8 Ω z nim, 4,4 Ω bez), a przy płaszczyznach co 0,11 mm już bez niego jest 1,8 Ω przy 100 MHz.

**Źródła.**
- Własna dokumentacja projektu, `dist/.skills/pcbcraft/knowledge/routing.md:29`: „Ground → power | 100 nF between that power net and ground beside the via. **A ground via cannot do it**”.
- Siemens EDA, blog *Electronic Systems Design* (`?p=976`), wtórne: przy tym samym napięciu „a via will work. But if they are at different potentials, a capacitor should be used”.
- Altium, *Vias 101, part 2*, wtórne: mały kondensator między GND a PWR blisko przejścia.
- TI SPRACP4A, 2.4 (nota producenta): odniesienia do zasilania należy unikać, a gdy się nie da, zaleca kondensatory **i** przelotki masy.

**Jak często.** To najczęstszy układ czterech warstw. Obie publiczne płytki demonstracyjne z czterema warstwami i pełną parą masa/zasilanie (`video`: GND/+5V, `kit-dev-coldfire`: GND/+3.3V) dostają 590 i 110 zgłoszeń, a rada z każdego z nich nie naprawia niczego.

**Próba obalenia.** `EMCValidator.md:198` opisuje regułę zgodnie z kodem, ale uzasadnia ją zmianą odniesienia, której przelotka tu nie usuwa. Komunikat nie zastrzega przypadku zasilania.

**Poprawka.** Rozróżnić w `Planes`, jaką sieć ma płaszczyzna. Dla pary masa/zasilanie szukać obsadzonego kondensatora między tymi dwiema sieciami z przelotkami do obu, a w komunikacie radzić kondensator albo zmianę warstwy na taką z masą.

### T02. Sygnał z napięciem w nazwie jest brany za zasilanie (wysoka)

**Miejsce.** `crates/domain/src/net/roles.rs:55–64`: `is_power` jest prawdą, gdy jakikolwiek człon nazwy jest napięciem, o ile nie ma słowa z listy `QUALIFIERS` (`:5`). Korzystają z tego `crosstalk.rs:95`, `board-edge`, `returns.rs:214`, `decoupling.rs:149` i `roles.rs:192`.

**Odtworzenie** (`r09_names`), ta sama geometria:

| Nazwa | board-edge | return-path | crosstalk |
|---|---|---|---|
| `SPI_CLK` | FAIL | FAIL | FAIL |
| `SPI_CLK_3V3`, `MCLK_1V8`, `I2S_BCLK_1V8` | PASS | PASS | PASS |

W drugą stronę, na publicznej płytce `jetson-agx-thor-baseboard` (`r09_jetson`, `r09_vias`): z 69 zgłoszeń `decoupling` aż 58 to „no decoupling capacitor on …” na 54 sieciach, które nie są zasilaniem (`I2C0_SDA_1V8`, `VSYNC_CAM0_3V3`, `3V3_SW`, `16V_BOOT`), a dwa dalsze dotyczą `~{VDDIN_PWR_BAD}`. Jednocześnie 24 sieci sygnałowe z 62 przelotkami w ogóle nie trafiają do `return-path`. Fałszywy błąd ma też płytka `video` (`Net-(U10-VIN_C)`).

**Źródło.** Własna dokumentacja: `EMCValidator.md:179–180` mówi, że napięcie w nazwie oznacza szynę, a wyjątkiem są słowa sterujące. Reguły `crosstalk`, `board-edge` i `return-path` mają jednak dotyczyć „signal nets”, a magistrala I²C sygnałem jest.

**Jak często.** Wszędzie, gdzie są przesuwniki poziomów i nazwy `..._3V3` / `..._1V8`: płytki z procesorem 1,8 V, modułem lub FPGA.

**Próba obalenia.** Wpis w `product.frequencies` przywraca zegar, ale trzeba wiedzieć, że go zgubiono; żadna uwaga o tym nie mówi. Dla zwykłych sygnałów i dla `decoupling` obejścia nie ma (`sensePins` działa na pojedyncze piny).

**Poprawka.** Uznawać za szynę nazwę, w której napięcie jest całością albo stoi obok słowa zasilania. Gdy jest inny człon, rozstrzygać typem pinów ze schematu (`power_in`, `power_out`), tak jak już robi `converter-loop`. Wypisywać w uwadze, które sieci pominięto jako zasilanie.

### T03. Sześć warstw: „ta sama płaszczyzna” bez pytania, która jest bliżej (średnia)

**Miejsce.** `geometry/returns.rs:71–83`: wystarczy jedna wspólna płaszczyzna sąsiednia, a grubość izolacji nie jest brana pod uwagę.

**Odtworzenie** (`r20_rest`): F / GND / sygnał / GND / +3V3 / B, izolacja 0,1 / 0,55 / 0,11 / 0,55 / 0,1 mm. `SPI_CLK` z F na trzecią warstwę, najbliższa przelotka masy 25 mm dalej: PASS z uwagą „no signal via changes its reference plane”.

**Rachunek.** Linia między dwiema płaszczyznami dzieli prąd powrotny odwrotnie do odległości: 0,55/(0,55 + 0,11) = 83 % płynie w czwartej warstwie, a na F całość w drugiej. Większość prądu musi więc zmienić płaszczyznę.

**Źródło.** `dist/.skills/pcbcraft/knowledge/stackup-impedance.md`: na typowych tanich płytkach trzecia warstwa leży 0,1–0,2 mm od czwartej i 0,4–0,55 mm od drugiej, „Its signals return in the fourth”.

**Jak często.** Typowy stos sześciu warstw tanich wytwórni; dotyczy przejść z warstwy zewnętrznej na dalszą wewnętrzną. *Próba obalenia:* przy równych odległościach płynie tamtędy 50 % i zarzut słabnie; dokumentacja reguły mówi „share no adjacent plane” i nie zastrzega grubości.

**Poprawka.** Odniesieniem warstwy jest płaszczyzna z udziałem prądu powyżej na przykład 70 %. Grubości są już dostępne w `Model::dielectric_mm`.

### T04. `PortImmunity`: seria impulsów oceniona po trzech impulsach (średnia)

**Miejsce.** `crates/application/src/circuit/disturb.rs:15` (`PULSES = 3`), `:22` (`PERIOD = 10 µs`), `:137–138`. `validate/port_immunity.rs:428–456`: narastanie z impulsu na impuls jest tylko uwagą i status zostaje PASS.

**Odtworzenie** (`r11_burst`): wejście 24 V, szeregowa dioda Schottky'ego, 2,2 µF (zostaje 50 %), limit 36 V.

| Obciążenie, poziom | Domyślnie, 3 impulsy | 75 impulsów, 100 kHz | 75 impulsów, 5 kHz |
|---|---|---|---|
| 5 mA, 500 V | 27,2 V PASS | **61 V** FAIL | 30,6 V PASS |
| 5 mA, 1 kV | 30,8 V PASS | **101 V** FAIL | **51,6 V** FAIL |
| 50 mA, 500 V | 26,6 V PASS | 36,0 V PASS | 26,0 V PASS |
| 50 mA, 1 kV | 30,1 V PASS | **75,2 V** FAIL | 28,3 V PASS |
| 0,5 mA, 500 V | – | – | **59 V** FAIL (3 impulsy: 29,6 V PASS) |

Wynik zależy więc od obciążenia i częstości: przy 50 mA i 5 kHz trzy impulsy wystarczają, przy 0,5 mA (urządzenie w uśpieniu) nie wystarczają ani przy 500 V, ani przy 1 kV.

**Źródła.** TI SBAA548A (nota producenta): seria ma „75 fast pulses”, 15 ms przy 5 kHz i 0,75 ms przy 100 kHz. ETSI EN 301 489-1 V2.2.3, 9.4 (pierwotne, pełny tekst): 0,5 kV na portach sygnałowych i DC, 1 kV na sieciowym, powtarzanie 5 kHz, a dla xDSL 100 kHz.

**Próba obalenia.** `PortImmunity.md:51` mówi o 75 impulsach i o uwadze, a uwaga rzeczywiście się pojawia. Test ma jednak chronić przed zmianą części w automatycznym uruchomieniu, gdzie liczy się status.

**Poprawka.** Gdy `drift()` stwierdza ruch w stronę limitu, zwracać co najmniej ostrzeżenie, tak jak przy sygnale, który jeszcze rośnie na końcu czasu. Albo domyślnie liczyć 75 impulsów na portach zasilania: przy 100 kHz trwa to poniżej sekundy.

### T05. Zegary i pary o zwykłych nazwach są pomijane bez uwagi (średnia)

**Miejsce.** `domain/src/net/roles.rs:179–184`: człon musi być równy słowu albo mieć po nim cyfrę, więc sklejone nazwy nie pasują. `roles.rs:305–325`: pary tylko z `_P/_N`, `_DP/_DM`, `_DP/_DN`, `_D+/_D-` oraz `+`/`-` ze znanym słowem.

**Odtworzenie** (`r09_names`):
- `SPICLK`, `DCLK`, `PCLK`, `HCLK`, `SDCLK`, `TXC`, `CLKOUT`, `ETH_MDC`: `clock-routing` PASS, a trzy inne reguły tylko ostrzegają zamiast dać błąd.
- Pary z różnicą 53,1 ps: `USB_DP/DM`, `USB_D_P/N`, `ETH_TX_P/N` dają FAIL. `USBDP/USBDM`, `U1D+/U1D-`, `ETH_TXP/TXN`, `TRD0+/-`, `HDMI_CLKP/N`, `TX0P/N`, `Net-(J1-D+)`, `CANH/CANL`, `RS485_A/B` dają PASS bez uwagi.
- Publiczna płytka `StickHub` jest koncentratorem USB: 7 z 8 jej par nazywa się `U1D+` … i nie jest sprawdzonych, a `U4D+/U4D-` trafia do `crosstalk` jako dwie obce sieci.
- `clock-routing.nets = [DCLK]` nie zmienia `board-edge` (dalej ostrzeżenie), a `product.frequencies: DCLK` zmienia na FAIL (`r20_rest`).

**Źródło.** `EMCValidator.md:203` podaje listę końcówek, więc zachowanie jest opisane, ale wymienia też `CAN` i `RS485` jako słowa par, a ich zwykłych nazw nie rozpoznaje.

**Próba obalenia.** Dla zegarów jest `product.frequencies` (`product.md:30`) i umiejętność certyfikacji każe je wypełnić. Dla `diff-pair-skew` pary nazwać się nie da: klucz `pairs` ma tylko `pair-impedance`.

**Poprawka.** Rozpoznawać końcówki `P/N`, `DP/DM`, `H/L`, `A/B`, gdy obie sieci istnieją i są na wspólnym złączu lub układzie. Dodać `pairs` do `diff-pair-skew`. W uwadze podawać, ile par i zegarów znaleziono; „0 par” przy złączu USB powinno być ostrzeżeniem.

### T06. `crosstalk` zależy od podziału ścieżki na odcinki (średnia)

**Miejsce.** `emc/crosstalk.rs:94`: odcinki krótsze niż `minParallelMm` odpadają od razu. `:137`: długość jest liczona dla jednej pary odcinków i nie sumuje się.

**Odtworzenie** (`r03_crosstalk`): zegar 0,15 mm od `ADC_IN` na długości 40 mm, cztery warstwy.

| Zapis tej samej miedzi | Wynik |
|---|---|
| jeden odcinek 40 mm | FAIL, „run 40.0 mm” |
| odcinki po 10 mm i po 5 mm | FAIL, ale „run 10.0 mm” i „run 5.0 mm” |
| odcinki po 4,4 mm albo po 2 mm | PASS |
| odcinki po 4 mm, przesunięte o ±5 µm | PASS |

**Jak często** (`r03_demos`, własna miara na 17 płytkach publicznych): z 1684 par sieci na warstwie, które biegną obok siebie co najmniej 5 mm, 245 (14,5 %) nie ma ani jednego odcinka 5 mm. 197 z nich narzędzie nie wymienia na żadnej warstwie (jednej płytki, bez ścieżek w całości, nim nie sprawdzałem). Zwykle chodzi o 5–10 mm, ale na `jetson` `CAN0.DIN` i `CAN0.DOUT` biegną tak 26 mm.

**Źródło.** `EMCValidator.md:199`: „whose edge gap is under the spacing limit for at least `minParallelMm`” i „at any angle”. O podziale na odcinki nie ma mowy.

**Próba obalenia.** Drugiej kontroli, która by to łapała, nie ma. Pary o najdłuższych prostych odcinkach są wykrywane, stąd waga średnia.

**Poprawka.** Sumować wspólną długość po parze sieci i warstwie, a próg 5 mm stosować do sumy.

### T07. Szczelina w płaszczyźnie pod szybką ścieżką (średnia)

**Miejsce.** `emc/clock_routing.rs:132`: szczelina jest sprawdzana tylko przy więcej niż dwóch warstwach i gdy ponad `outerFraction` 0,5 długości leży na zewnątrz; dotyczy tylko sieci o nazwie zegara.

**Odtworzenie** (`r05_clock_gap`, `r15_partial_plane`), szczelina 1 × 45 mm w masie:

| Przypadek | Wynik |
|---|---|
| Dwie warstwy, 60 mm zegara nad szczeliną w jedynej masie | wszystko zielone, bez uwagi |
| Cztery warstwy, to samo | ostrzeżenie (dobrze) |
| Cztery warstwy, `SPI_MOSI` zamiast zegara | zielone |
| Sześć warstw, 43 % długości na zewnątrz, albo zegar w całości na In2 nad szczeliną | `clock-routing` zielone |
| Dwie warstwy, zegar 58 mm, masa tylko pod 30 % płytki | `clock-routing` PASS; ostrzega tylko ogólne wypełnienie w `ground-plane` |

**Źródła.** TI SCAA082A, 1.6 (nota producenta): szczelina w drodze powrotnej tworzy dużą pętlę, „the best solution is to avoid any slots in the ground reference plane”. `routing.md`: od około 5 mm obejścia naprawiać dla zegarów, par i przetwornic.

**Próba obalenia.** `EMCValidator.md:195` zastrzega „when an inner layer exists”, a umiejętność certyfikacji kieruje do skryptu `plane-gaps` („`EMCValidator` sees only the way of vias”). To więc opisana luka metody, ale zielony wynik na dwuwarstwowej płytce, gdzie ryzyko jest największe, nie ma żadnej uwagi.

**Poprawka.** Sprawdzać szczelinę także na dwóch warstwach i na warstwach wewnętrznych oraz dla par i sieci z `product.frequencies`; tam, gdzie reguła nie patrzy, napisać to w uwadze.

### T08. Elementy nieobsadzone liczą się jako ochrona (średnia)

**Miejsce.** `emc/decoupling.rs:63–68`, `emc/io_filtering.rs:49`, `emc/esd_path.rs:63–66` biorą wszystkie części. `model.is_fitted` (`emc/model.rs:275`) wołają tylko `port_protection.rs:268` i `converter_loop.rs:61`.

**Odtworzenie** (`r07_not_fitted`): zacisk D1 i jedyny kondensator C1 z DNP w schemacie i na płytce. `decoupling` PASS, `io-filtering` PASS, `esd-path` ocenia drogę nieistniejącego zacisku. Błąd daje tylko `port-protection`, i to wyłącznie po wypełnieniu `product.ports`.

**Źródło.** Własna dokumentacja: umiejętność certyfikacji (`dist/.skills/pcbcraft-certification/results.md:34`) sama radzi rezerwować miejsca „0 Ω or not fitted at first”, więc DNP jest tu przypadkiem oczekiwanym.

**Jak często.** Miejsca rezerwowe i warianty są w praktyce powszechne; warunek zawodzi, gdy DNP jest jedynym elementem ochronnym na sieci. *Próba obalenia:* `EMCValidator.md` zastrzega obsadzenie tylko przy `converter-loop`.

**Poprawka.** Filtrować przez `is_fitted` w budowie listy części, a nie w poszczególnych regułach.

### T09. Zworka jako filtr i ekran uziemiony przez cokolwiek (średnia)

**Miejsce.** `emc/classify.rs:83–85`: każda część `FB…` jest filtrem bez względu na wartość. `emc/port_protection.rs:356–375`: ekran jest „uziemiony”, gdy jakakolwiek część na jego sieci ma też pad masy, bez względu na wartość i obsadzenie.

**Odtworzenie** (`r08_ports`): `FB1 = 0R` daje PASS w `io-filtering` i `port-protection`; ta sama część jako `R1 = 0R` daje FAIL i ostrzeżenie. Ekran przez 1 MΩ, a obok kondensator DNP: PASS. Ekran wyłącznie przez kondensator DNP: PASS.

**Źródło.** Niezgodność wewnętrzna: `application/src/circuit/arguments.rs:111` traktuje `FB` o 0 Ω jako rezystor. Zworka w miejscu koralika to zalecenie własnej dokumentacji (`results.md:34`, jak w T08).

**Jak często.** Pierwsza rewizja płytki z rezerwą na koralik. *Próba obalenia:* `dist/.skills/emc/SKILL.md:70` mówi, że wystarcza oznaczenie `FB`, ale nie, że wartość 0 Ω też.

**Poprawka.** Użyć tego samego rozpoznania wartości, co w symulacji. Dla ekranu wymagać części obsadzonej o małej impedancji (0 Ω, koralik, kondensator od około 1 nF), a połączenie samym rezystorem zgłaszać.

### T10. Węzeł przełączający: nazwy i podwójne liczenie miedzi (średnia)

**Miejsce.** `domain/src/net/roles.rs:189–204` i `emc/switching_copper.rs:44` oraz `:49`.

**Odtworzenie** (`r10_switch`), 160 mm² przy limicie 100 mm²: `SW`, `LX`, `SW_NODE`, `Net-(U1-SW)` dają FAIL. `VSW`, `SW_3V3`, `3V3_SW`, `/DCDC/16V_PHASE`, `SW1`, `Net-(L1-Pad1)` dają PASS. Na `jetson` reguła przechodzi, choć osiem przetwornic ma sieci w rodzaju `/DCDC/3V3_SW`, a `converter-loop` na tej samej płytce znajduje je po pinach symbolu.

W drugą stronę: ta sama miedź 70,4 mm² jako strefa daje ostrzeżenie, a z trzema ścieżkami wewnątrz strefy 112,4 mm² i **FAIL**.

**Źródło.** `EMCValidator.md:193` opisuje listę nazw i wyjątek `VBAT_SW`; mówi o „copper area”, czyli o powierzchni, a nie o sumie zapisów.

**Próba obalenia.** `nets` można uzupełnić, ale nazwy z napięciem odpadają wcześniej przez `is_power`, więc `nets` ich nie przywraca.

**Poprawka.** Brać węzły z `converter-loop` (piny `SW`, `LX`, `PH`), nazwy tylko w braku schematu. Liczyć powierzchnię sumy figur.

### T11. Reguła 3W na dwóch warstwach (średnia)

**Miejsce.** `emc/crosstalk.rs:78–90`: przy dwóch warstwach limitem jest **mniejsza** z wartości 3h i 2 × szerokość.

**Odtworzenie:** ścieżki 0,2 mm, h = 1,51 mm: odstęp 0,39 mm FAIL, 0,41 mm PASS.

**Rachunek** (`c03_coupling`, własna metoda momentów; kontrola: 0,307 nH/mm wobec 0,302 z Hammerstada dla linii 50 Ω):

| Dopuszczony odstęp | Lm/L | górna granica NEXT |
|---|---|---|
| 2 warstwy 1,6 mm: 0,40 mm | 0,435 | 21,7 % |
| 2 warstwy 0,8 mm: 0,40 mm | 0,318 | 15,9 % |
| 4 warstwy: 3h = 0,63 mm | 0,068 | 3,4 % |
| 3W dla linii 50 Ω (W ≈ 2h) | 0,046–0,059 | 2,3–2,9 % |

Ta sama reguła na dwóch warstwach dopuszcza około sześć razy większe sprzężenie niż na czterech.

**Źródła.** LearnEMC, pytanie z 29.09.2025 (wtórne, akademickie): „3H is a much better guideline”, a 3W jest mylące; wystarcza tylko wtedy, gdy szerokość jest zbliżona do wysokości.

**Próba obalenia.** TI SCAA082A, 1.4, podaje bez warunków „at least 2 times the trace width apart”, czyli dokładnie próg z kodu. Reguła jest też opisana w dokumentacji, a błąd (nie ostrzeżenie) daje tylko zegar obok wejścia analogowego. 3h na dwóch warstwach to 4,5 mm i zalałoby raport.

**Poprawka.** Oceniać na dwóch warstwach samo sprzężenie, na przykład 1/(1 + (s/h)²) razem z długością, albo zostawić próg i pisać w komunikacie, że na dwóch warstwach 3W nie ogranicza przesłuchu.

### T12. Sam koralik ferrytowy jako ochrona przed ESD (średnia)

**Miejsce.** `emc/port_protection.rs` (`is_filter` kończy drogę), `EMCValidator.md:201`: „a ferrite, or a choke on the way is enough”.

**Symulacja** (`r12_ferrite.rhai`, ngspice przez pcbcraft, 8 kV w styku, wejście układu 5 pF z diodami do zasilania i masy):

| Między złączem a układem | Prąd w układ, dioda 1 Ω | Energia | dioda 5 Ω |
|---|---|---|---|
| nic | 29,7 A | 14,6 µJ | 29,3 A, 71,9 µJ |
| koralik 120 / 600 / 2200 Ω | 22,3 / 18,6 / 16,6 A | 14,4 / 14,7 / 15,3 µJ | 21,9 / 18,4 / 16,5 A, 71–76 µJ |
| rezystor 100 Ω (według reguły za mało) | 19,4 A | 11,0 µJ | 19,1 A, 54,6 µJ |
| zacisk | 18,3 A | 2,3 µJ | 7,7 A, 1,0 µJ |
| zacisk i 100 Ω | 0,6 A | 0,0 µJ | 0,6 A |

Koralik nie zmniejsza energii i wypada najwyżej tak, jak rezystor 100 Ω, który ta sama reguła uznaje za niewystarczający. Model koralika jest liniowy, więc prawdziwy wypada gorzej: sam pcbcraft pisze przy tej symulacji, że koralik traci 70–85 % indukcyjności przy piątej części prądu znamionowego.

**Źródła.** sigcon.com, *SMT Ferrites* (EDN, wtórne): przy wzroście prądu ze 100 do 300 mA impedancja 0603 spada z 400 do 120 Ω.

**Próba obalenia.** Napięcie przeskoku i rezystancja układu są moim założeniem; kolejność wyników nie zmieniła się dla 1 i 5 Ω ani dla 2 i 8 kV. Pewność średnia.

**Poprawka.** Koralik bez zacisku lub kondensatora traktować jak rezystor: ostrzeżenie zamiast PASS.

### T13. `harmonics_of` z częstotliwością katalogową (średnia)

**Miejsce.** `domain/src/spectrum/comparison.rs:184–212`: punkt należy do harmonicznej tylko w obrębie połowy pasma pomiarowego (4,5 kHz przy 9 kHz) od n × f. `domain/src/circuit/response.rs:84`: dokładnie n × f.

**Odtworzenie** (`r13_spectrum`), piki 12 dB ponad limit, `product.frequencies: U3: 500kHz`:

| Prawdziwa częstotliwość | Wynik z `harmonics_of: U3` |
|---|---|
| 500 i 498 kHz | FAIL, 12 dB |
| 494 kHz | FAIL, 11,1 dB, ale już tylko dwie pierwsze harmoniczne |
| 490 kHz (−2 %) | FAIL, 5,7 dB |
| 485 kHz (−3 %) | **PASS**, „7.6 dB below the limit” |
| 460 kHz (−8 %) | **PASS**, „25.5 dB below” |

`FrequencyResponse` (`r14_response`): rezonans filtru 480 kHz, 226 Ω przy limicie 40 Ω: z `harmonics_of: U3` PASS, bez niego FAIL.

**Źródło.** TI TPS54331, karta katalogowa, tabela *Electrical Characteristics*: 456 / 570 / 684 kHz, czyli ±20 % (pierwotne, pełny tekst).

**Próba obalenia.** `SpectrumLimits.md:128` radzi wpisać częstotliwość zmierzoną, a uwaga mówi „only the harmonics of U3 were looked at”. `dist/.skills/pcbcraft-certification/settings.md:73` radzi drugi test bez tego klucza. Przykłady w `FrequencyResponse.md:28` i `tests.md:154` tej samej umiejętności używają go jednak z wartością nominalną.

**Poprawka.** W `SpectrumLimits` szukać najwyższego punktu w tolerancji (na przykład ±20 % × n, do połowy odstępu między harmonicznymi) i ostrzec, gdy poza harmonicznymi coś przekracza limit. W `FrequencyResponse` brać najgorszą wartość w tolerancji.

### T14. `port-protection`: nieczytelna wartość daje PASS (niska)

`emc/port_protection.rs:245–255`: rezystor od 10 Ω i kondensator, którego wartości nie da się odczytać, wystarczają. Odtworzenie (`r08_ports`): R1 = 100R i C1 = 10pF daje ostrzeżenie „up to 7.5 kV”, a z C1 o nieczytelnej wartości PASS bez uwagi. Zachowania nie opisuje `EMCValidator.md:201`. Warunek: numer katalogowy zamiast pojemności przy małym kondensatorze za rezystorem; rzadkie. *Poprawka:* PASS zamienić na ostrzeżenie „nie znam C1”.

### T15. `diff-pair-skew` sumuje całą miedź sieci (niska)

`emc/diff_pair_skew.rs:42–49`. Odtworzenie (`r16_pairs`): para równej długości z odgałęzieniem 6 mm do punktu pomiarowego: „differ by 33.0 ps”, FAIL. Linia naprawdę dłuższa o 6 mm: FAIL 33 ps, a po dodaniu odgałęzienia 6 mm na drugiej linii PASS. Przelotki nie są liczone (około 11 ps na 1,6 mm, rachunek w `c18_numbers`). Rzadkie, bo odgałęzienia na szybkich parach są same w sobie błędem, ale łączą się tak podwójne styki USB-C. *Poprawka:* liczyć drogę między padami i doliczyć przelotki.

### T16. `pair-impedance` ocenia średnią (niska)

Odtworzenie (`r16_pairs`, `r20_rest`): połowa linii 72 Ω, połowa 114 Ω: PASS, „92.8 Ω over 40 mm, from 72 to 114 Ω, wanted 90 Ω ± 10 %”. Sama połowa 114 Ω daje ostrzeżenie. `EMCValidator.md:204` mówi, że to średnia, a zakres jest w uwadze, stąd waga niska. *Poprawka:* ostrzegać, gdy odcinek dłuższy niż próg długości danej magistrali jest poza tolerancją.

### T17. `FrequencyResponse`: szczyt między punktami (niska)

`validate/frequency_response.rs:27`: 200 punktów na dekadę. Odtworzenie (`r14_response`), rezonans 50,3 kHz:

| Dobroć | Prawdziwy szczyt | Znaleziony (trzy różne `from`) | 1000 punktów |
|---|---|---|---|
| 10 | 31,6 Ω | 31,6–31,7 Ω | 31,8 Ω |
| 30 | 95,2 Ω | 91,3–93 Ω (do −0,4 dB) | 95,2 Ω |
| 100 | 316 Ω | 225–255 Ω (do −3,0 dB) | 314–315 Ω |

Przy limicie 250 Ω ten sam obwód ma PASS dla `from` 1 kHz i 1,006 kHz, a FAIL dla 1,003 kHz. `FrequencyResponse.md:48` uprzedza o wąskich szczytach. Dobroć 100 ma tylko filtr bez tłumienia z kondensatorami ceramicznymi. *Poprawka:* zagęścić siatkę wokół każdego lokalnego ekstremum.

### T18. `via-stitching`: promień zamiast odstępu (niska)

`emc/via_stitching.rs:58` i `:108`: ograniczona jest odległość najdalszej miedzi od przelotki. Odtworzenie (`r06_stitching`), λ/20 = 14,29 mm: siatka 16 mm (λ/17,9) i 20 mm (λ/14,3) przechodzi, a także rząd przelotek co 28 mm (λ/10). Źródła mówią o odstępie: JLCPCB, *Via Stitching* (wtórne): „stitching pitch at or below one-twentieth of the in-board wavelength”. *Próba obalenia:* `EMCValidator.md:196` opisuje odległość zgodnie z kodem, a JLCPCB uznaje λ/10 za dopuszczalne przy zwykłym łączeniu mas. *Poprawka:* próg λ/40 dla odległości albo zdanie w dokumentacji, że odpowiada to odstępowi do λ/10.

### T19. `cavity-resonance`: prostokąt opisany (niska)

`emc/cavity.rs:32–33`. Odtworzenie (`r19_moved`): płytka 60 × 40 mm: 1191,0 / 1786,5 / 2147,1 MHz (poprawnie). Obrócona o 30°: 993,0 / 1105,5 / 1486,0 MHz, czyli do −38 %. To samo dotyczy płytek w kształcie L lub okrągłych. Wynik jest informacyjny. *Poprawka:* najmniejszy prostokąt po obrocie i uwaga, gdy obrys nie jest prostokątem.

### T20. Ekspozycja od kilku nadajników (niska)

`radio_integration/power.rs:209`. Odtworzenie (`r17_radio`): 35 dBm przy 5,5 GHz i 34 dBm przy 1,9 GHz w odległości 17 cm: PASS. Własny rachunek: 8,71/10 + 6,92/9,5 = **1,60**. Uwaga mówi „each entry alone; what sends at the same time adds up”, więc użytkownik jest uprzedzony. Typowe moduły są o rząd wielkości poniżej limitu (100 mW w 20 cm to 2 %). *Poprawka:* wypisywać sumę udziałów i ostrzegać powyżej 1.

### T21. Nieścisłości w dokumentacji i komunikatach (niska)

1. **`dist/.skills/pcbcraft/knowledge/emc-design.md:18`:** „5 MHz with 1 ns edges is worse than 50 MHz with 4 ns” jest odwrotnie. Obwiednia trapezu wysoko ponad 1/(π·t_r) to 2A·f₀/(π²·f²·t_r), a f₀/t_r wynosi 5·10¹⁵ wobec 12,5·10¹⁵. Rachunek (`c18_numbers`): przy 100 MHz zegar 50 MHz / 4 ns jest o 18 dB **wyżej**, a od 350 MHz o 8 dB. Zdanie jest prawdziwe dopiero, gdy stosunek czasów narastania przewyższa stosunek częstotliwości. Także „with full strength to 1/(π·t_r)” jest nieścisłe: obwiednia spada o 20 dB na dekadę już od 1/(π·τ).
2. **`port_immunity.rs:454`:** „and further in a whole burst” pojawia się także przy `pulses: 75`, czyli po całej serii (`r11_burst`).
3. **`EMCValidator.md:212` i `port_protection.rs:48–49`:** z długości kabla wynikają serie (od 3 m) i udary (od 30 m). Dla urządzeń radiowych EN 301 489-1 V2.2.3 wymaga więcej: 9.5 zaburzenia przewodzone RF 3 V, 150 kHz–80 MHz, także od 3 m; 9.4 serie na porcie sieciowym zawsze; 9.8 udar 1 kV na portach z kablem na zewnątrz bez progu długości. Opis nie zastrzega, że lista jest niepełna.
4. **`compliance-eu.md`, wiersz „Exposure to fields”:** prawdziwe jest, że EN 62311 i EN 62479 nie są cytowane pod RED, ale brakuje cytowanej EN 50566:2017 z A1:2023 i A2:2025 dla urządzeń w ręku i na ciele (decyzja (EU) 2026/2003, wiersz 4b, kopia tekstu). Strona każe jej tylko „poszukać”.

## Sprawdzone i poprawne

| Liczba lub wzór | Miejsce | Źródło lub rachunek | Werdykt |
|---|---|---|---|
| Przebieg ESD 4 kV: 14,92 A, 0,81 ns, 8,01 A w 30 ns, 4,02 A w 60 ns, 0,58 µC | `domain/src/circuit/disturbance.rs` | `c11_waveforms`; 15 / 8 / 4 A i 150 pF · 4 kV = 0,60 µC | poprawne |
| Impuls serii: szczyt 1,003, 5,12 ns, 49,4 ns | jw. | `c11_waveforms`; 5/50 ns (TI SLVA711, rys. 5) | poprawne |
| Udar 1,2/50 i 8/20 µs: 1,47 µs, 50,7 µs, 499 A, 7,65/19,7 µs | jw. | `c12_surge` | poprawne |
| Sprzężenia udaru: 18 µF 483 A, 9 µF + 10 Ω 83,0 A, 0,5 µF + 40 Ω 22,0 A | `disturbance.rs:94–96` | 1 kV / 2, 12, 42 Ω = 500, 83, 24 A | poprawne |
| 75 impulsów w serii | `PortImmunity.md:51` | TI SBAA548A | poprawne |
| dBm → dBµV: 106,99 (50 Ω) | `domain/src/spectrum` | `c18_numbers` | poprawne |
| Pasmo pomiarowe: 20·log dla impulsów, porządek detektorów | jw. | `c18_numbers`, `r13_spectrum`: 1 kHz wobec limitu 9 kHz „decides nothing” | poprawne, ostrożne |
| Limit na schodku: niższy przy 500 kHz; interpolacja logarytmiczna 61,76 dBµV przy 250 kHz | jw. | 47 CFR 15.107(a), eCFR 2026-12-28 (pierwotne) | poprawne |
| Luka w przebiegu, krok większy niż pół pasma, za krótki przebieg, odwrócona kolejność, zła jednostka | jw. | `r13_spectrum`: każdy przypadek jest błędem | poprawne |
| Limity w dokumentacji: 47 CFR 15.107(a) | `SpectrumLimits.md` | eCFR 2026-12-28 | poprawne |
| EIRP, 10 W/m² w 2,24 cm (18 dBm), 61 V/m w 2,26 cm, λ/2π | `domain/src/radio.rs` | `r17_radio` | poprawne |
| 20 dBm „for any combination of power level and intended antenna assembly” | `RadioIntegration.md` | EN 300 328 V2.2.2, 4.3.2.2.3 (pierwotne, pełny tekst) | poprawne |
| Obszar anteny po obrocie o 0/90/180/270° i na spodzie | `radio_integration/antenna.rs` | `r17_radio`, 8 przypadków | poprawne |
| Impedancja par 98,0 / 71,6 / 131,8 Ω | `domain/src/field/cut.rs` | `c16_impedance`, własne różnice skończone z maską: 95,7 / 70,2 / 128,8 Ω | zgodne do 2,4 % |
| Indukcyjność ścieżki nad płaszczyzną 0,421 / 0,273 / 0,809 / 0,644 nH/mm | `application/src/field/inductance.rs` | `c17_inductance`: 0,387 / 0,250 / 0,772 / 0,619 | zgodne do 4–9 %, z zapasem |
| λ/20 = 14,29 mm (500 MHz), 57 mm (25 MHz × 5) | `via_stitching.rs`, `product.md:30` | `c18_numbers` | poprawne |
| Rezonans płaszczyzn 1191,0 / 1786,5 / 2147,1 MHz (60 × 40 mm) | `cavity.rs` | `c18_numbers` | poprawne dla prostokąta |
| Opóźnienie 5,5 ps/mm na zewnątrz | `diff_pair_skew.rs:28` | własne 5,35–5,52 bez maski, 5,74–5,84 z maską | poprawne |
| Wynik niezależny od przesunięcia i od obrotu o 90° (`return-path`, `crosstalk`, `via-stitching`) | reguły EMC | `r19_moved` | poprawne |
| EN 301 893 V2.2.1 cytowana, V2.1.1 do 2028-05-15; EN 301 489-17 V3.3.1 i EN 303 687 V1.1.1 z ograniczeniami | `compliance-eu.md` | decyzja (EU) 2025/893, kopia tekstu | poprawne |
| Lista EMC bez zmian od 9 czerwca 2022 | `compliance-eu.md` | strona Komisji o normach EMC | zgodne |

## Braki wobec tego, co narzędzie deklaruje

- **Zaburzenia przewodzone RF (IEC 61000-4-6)** nie mają testu ani uwagi, choć EN 301 489-1, 9.5, wymaga ich na tych samych portach co serii impulsów. `PortImmunity` zna `esd`, `surge`, `burst` i `dip`.
- **Podsumowanie pokrycia.** Żadna reguła nie mówi, ile zegarów, par, szyn i portów rozpoznała. To najtańsza ochrona przed T02, T05 i T10.
- **Nazwanie par** dla `diff-pair-skew` i `crosstalk` (T05).
- **Kondensator przy zmianie odniesienia** (T01) i **szczeliny** poza zegarami (T07).
- **Nadajniki o kilku torach.** Dokumentacja `product.radio` nie mówi, czy `power` jest dla jednego toru, czy dla wszystkich; dwa tory to +3 dB.

## Nieudowodnione podejrzenia

- Próg wypełnienia 25 % czyni warstwę „płaszczyzną” na całej płytce. W moich próbach (`r15_partial_plane`) inne reguły to wychwyciły, ale na B.Cu nad pustą częścią In2 odniesienie może być złe.
- `decoupling` uznaje dowolny kondensator w pobliżu, więc 100 µF przy pinie i jedno 100 nF daleko na tej samej szynie przechodzi. Zachowanie opisane; skutku nie policzyłem.
- Skan z krótkim czasem przebywania może nie złapać emisji przerywanej. `SpectrumLimits` nie pyta o czas; w dokumentacji zastrzeżenia nie szukałem dokładnie.
- Trzecie wydanie IEC 61000-4-2 (2025) dodaje wymagania kalibracji i załącznik E o złączach. Dokumentacja powołuje się na wydanie z 2008; wpływu na przytoczoną tabelę 4 nie sprawdziłem, bo znam tylko podgląd.

## Źródła

**Pierwotne, pełny tekst:** ETSI EN 301 489-1 V2.2.3 (2019-11); ETSI EN 300 328 V2.2.2; 47 CFR część 15 (eCFR, stan na 2026-12-28); karta katalogowa TI TPS54331.

**Pierwotne, podgląd (spis treści i przedmowa):** CISPR 32 wyd. 2.1; IEC 61000-4-2:2025 wyd. 3.

**Noty producentów:** TI SCAA082A *High-Speed Layout Guidelines* (2017); TI SLVA711 (2015); TI SBAA548A; TI SPRAAR7J i SPRACP4A, rozdz. 2.4. Ostatnie trzy czytane przez narzędzie do stron internetowych.

**Wtórne:** LearnEMC, *Question of the Week*, 2025-09-29; blog Siemens EDA *Electronic Systems Design* (`?p=976`); Altium *Vias 101, part 2*; JLCPCB *Via Stitching in PCB Design*; sigcon.com *SMT Ferrites*. Czytane przez to samo narzędzie, więc cytaty warto potwierdzić.

**Stan prawny:** strony Komisji Europejskiej o normach RED i EMC; tekst decyzji (EU) 2025/893, 2025/2499, 2026/2003 i 2026/2770 z kopii na lawplayer.com, bo EUR-Lex oddawał pustą stronę. Kopia nie jest tekstem urzędowym.

**Niedostępne:** EUR-Lex (pusta treść), IEC 61000-4-4 i 4-5 oraz EN 55032 (płatne; nie przytaczam ich treści), Analog Devices *Ferrite Beads Demystified* (brak odpowiedzi serwera i odmowa kopii), ITU (odrzuca pobieranie automatyczne).
