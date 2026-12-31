# Punkty do weryfikacji: sprawdzanie EMC i RED w pcbcraft

Oceniany stan: commit `578ff04`. To są **twierdzenia do sprawdzenia, a nie ustalone fakty**. Część może być błędna, przesadzona, nieistotna w praktyce albo wzajemnie sprzeczna. Podane liczby i źródła pochodzą od autorów twierdzeń.

Skróty ścieżek: `emc/` = `crates/application/src/validate/emc/`, `val/` = `crates/application/src/validate/`, `geo/` = `crates/application/src/geometry/`, `dom/` = `crates/domain/src/`, `docs/` = `docs/user-guide/`, `skills/` = `dist/.skills/`.

## A. Widmo i limity

**Z01.** Przycięcie zakresu (`from`/`to`) zmienia limit na granicy pasm. `LimitLine::between` usuwa pasmo, z którego zostaje sam punkt, więc dla punktu dokładnie na granicy zostaje tylko limit drugiego pasma. Próba: 58 dBµV przy 5 MHz, limity 56 i 60 dBµV; zakres 4,996–5,004 MHz daje `failed` (−2 dB), zakres 5,000–5,004 MHz `passed` (+2 dB). Miejsce: `val/spectrum_limits.rs:457-468`, `dom/spectrum/limit_line.rs:134-163`. Źródło: 47 CFR 15.107(a) (na granicy obowiązuje niższy limit).

**Z02.** Współczynnik sondy lub kabla z tabeli jest dodawany tylko na częstotliwości punktu, choć przy `swept` program uznaje, że maksimum może leżeć gdziekolwiek między sąsiadami. Próba: dwa punkty po 49 dBµV przy 1 i 2 MHz, limit 50, korekcja 0 dB na końcach i +10 dB przy 1,5 MHz: `passed` z zapasem 1 dB. Miejsce: `val/spectrum_limits.rs:351-399`, `dom/spectrum/mod.rs:142-158`. Źródło: Keysight AN 150, rozdz. 2 (detektor szczytowy).

**Z03.** W trybie `harmonics_of` jedna próbka może zaliczyć kilka harmonicznych, a kontrola luk jest wyłączona. Próba: podstawa 50 Hz, limity 50 dBµV w pasmach 45–55, 95–105 i 145–155 Hz, jeden wiersz 100 Hz, 40 dBµV, RBW 120 Hz: `passed`. Miejsce: `dom/spectrum/comparison.rs:89-96,184-211`, `dom/spectrum/mod.rs:153-158`. Źródło: `docs/tests/SpectrumLimits.md:110-112`, IEC 61000-4-7 (zakres).

**Z04.** Przeliczenie między pasmami odbiornika (`Receiver::bounds`, od 0 do 20·log10(B2/B1) dB) nie jest ogólną granicą błędu, bo pomija zbocze filtru. Próba: filtry Gaussa o szerokości B przy −6 dB, ton 57 dBµV leżący 60 kHz za końcem ocenianego zakresu, limit 50: z RBW 100 kHz `passed`, z wymaganym 120 kHz `failed`. Twierdzenie dodatkowe: przy śladzie z RBW 1 MHz i wymaganym 120 kHz ten sam mechanizm daje fałszywy `failed`. Miejsce: `dom/spectrum/mod.rs:69-80`, `dom/spectrum/comparison.rs:146-159`. Źródło: Rohde & Schwarz, opis kształtu filtru RBW.

**Z05.** `harmonics_of` szuka tylko dokładnie przy n·f z `product.frequencies`, bez tolerancji oscylatora. `SpectrumLimits`: piki 12 dB ponad limit, wpisane 500 kHz; prawdziwe 490 kHz daje `failed`, 485 kHz (−3 %) `passed`. `FrequencyResponse`: rezonans 480 kHz, 226 Ω przy limicie 40 Ω, przechodzi z `harmonics_of`, a bez niego nie. Miejsce: `dom/spectrum/comparison.rs:184-212`, `dom/circuit/response.rs:84`. Źródło: karta TI TPS54331 (456/570/684 kHz).

**Z06.** `harmonic-limits` przyjmuje ujemne `designMarginDb`; poziom 52 przy limicie 50 i rezerwie −3 dB daje `passed`. Miejsce: `emc/harmonic_limits.rs:143-156,176-191`. Źródło: `docs/tests/EMCValidator.md:219` (ujemny zapas to przekroczenie).

## B. Reguły geometryczne EMCValidator

**Z07.** `crosstalk` zależy od podziału ścieżki na odcinki: odcinki krótsze niż 5 mm odpadają, a wspólna długość pary sieci nie jest sumowana. Próby: jeden odcinek 12 mm `failed`, trzy po 4 mm `passed`; 90 mm w kawałkach po 4,5 mm `passed`. Na 17 publicznych płytkach demonstracyjnych KiCada 14,5 % par biegnących obok siebie co najmniej 5 mm nie ma ani jednego odcinka 5 mm. Miejsce: `emc/crosstalk.rs:91-95,132-140`. Źródło: `docs/tests/EMCValidator.md:199`; ADI AN-333.

**Z08.** `crosstalk` nie sprawdza warstw wewnętrznych (0,10 mm odstępu na 90 mm na In2.Cu: `passed`), a wynik o tym nie mówi. Miejsce: `emc/crosstalk.rs:91-95`.

**Z09.** Na dwóch warstwach limit odstępu to mniejsza z wartości 3h i 2W, co przy h = 1,5 mm dopuszcza duże sprzężenie: odstęp 0,41 mm przechodzi przy przesłuchu zbliżnym około 19–22 % (Lm/L ≈ 0,44) wobec 1,7–3,4 % na granicy dla czterech warstw. Miejsce: `emc/crosstalk.rs:78-90`. Źródła: LearnEMC, pytanie z 29.09.2025 („3H is a much better guideline”); przeciwnie TI SCAA082A, pkt 1.4.

**Z10.** `decoupling`, `io-filtering` i `esd-path` liczą części niemontowane (DNP) jak zamontowane. Jedyny kondensator lub TVS oznaczony DNP daje `passed`, a usunięty `failed`. `port-protection` i `converter-loop` filtrują poprawnie. Miejsce: `emc/decoupling.rs:63-68`, `emc/io_filtering.rs:49`, `emc/esd_path.rs:63-66`, `emc/model.rs:275`. Źródło: dokumentacja KiCad (DNP), `skills/pcbcraft-certification/results.md:34`.

**Z11.** `decoupling` zalicza kondensator dowolnej wartości: 22 pF zamiast 100 nF przechodzi (723 Ω wobec 0,16 Ω przy 10 MHz). Podobnie 100 µF przy pinie i jedno 100 nF daleko na tej samej szynie. Miejsce: `emc/decoupling.rs:62-84,296-312`. Źródło: rachunek.

**Z12.** `port-protection` uznaje sam ferryt lub dławik w szereg za wystarczającą ochronę przed ESD. Symulacja przy 8 kV: bez ochrony 29,7 A w układ, z koralikiem 120–2200 Ω 22–17 A, a ładunek (1,17 µC) i energia praktycznie bez zmian; HBM 2 kV to 1,33 A i 0,20 µC. Miejsce: `emc/port_protection.rs:286-287`, `emc/classify.rs:83`. Źródła: TI SLAA530B, 2.3.1; sigcon „SMT Ferrites”.

**Z13.** `port-protection` uznaje rezystor od 10 Ω razem ze 100 nF do masy za wystarczające, bez względu na kolejność R i C. Komentarz w kodzie mówi, że układ przejmie „the small rest”. Symulacja przy 8 kV (układ: diody do 3,3 V i masy z 1 Ω): 9,7–11 A i 0,93–1,1 µC trafia w układ, gdy kondensator jest za rezystorem. Miejsce: `emc/port_protection.rs:36-42,236-257`. Źródło: TI SLAA530B, tab. 5-1 i 2.3.3; ST AN5612.

**Z14.** `port-protection` przepuszcza rezystor (od 10 Ω albo o nieznanej wartości) prowadzący do sieci o nazwie zasilania, także gdy na tej szynie nie ma żadnego kondensatora. Miejsce: `emc/port_protection.rs:245-255`. Źródło: `docs/tests/EMCValidator.md:201`.

**Z15.** `port-protection`: rezystor od 10 Ω i kondensator o nieczytelnej wartości dają `passed` bez uwagi; ten sam układ z 10 pF daje ostrzeżenie „up to 7.5 kV”. Miejsce: `emc/port_protection.rs:236-255`.

**Z16.** Wynik `port-protection` zależy od kolejności odwiedzania części: J1 → równolegle 0 Ω i 10 kΩ → sieć ze 100 nF → U1 daje ostrzeżenie albo `passed` po samej zamianie oznaczeń R1 i R2, bo `seen` zapamiętuje tylko nazwę sieci. Miejsce: `emc/port_protection.rs:262-297`.

**Z17.** Część o oznaczeniu `FB…` jest filtrem także przy wartości 0 Ω: `FB1 = 0R` daje `passed` w `io-filtering` i `port-protection`, a ta sama część jako `R1 = 0R` nie. Miejsce: `emc/classify.rs:83-85`; niespójne z `crates/application/src/circuit/arguments.rs:111`.

**Z18.** Ekran złącza jest „uziemiony”, gdy jakakolwiek część na jego sieci ma pad masy: przechodzi sam rezystor 1 MΩ i sam kondensator DNP. Miejsce: `emc/port_protection.rs:356-375`.

**Z19.** Bez `product.ports` test `port-protection` niczego nie ocenia, a wynik to zielony `passed` z uwagą, choć istnieje stan „skipped”. Miejsce: `emc/port_protection.rs:119-133`.

**Z20.** Na dwóch warstwach `clock-routing` nie sprawdza masy pod zegarem. Zegar 60 mm w poprzek przecięcia lub nad szczeliną 45 mm w jedynej masie, a także zegar całkiem bez masy pod sobą, przechodzi bez uwagi. Miejsce: `emc/clock_routing.rs:132`. Źródła: TI SCAA082A, pkt 1.6; zastrzeżenie „when an inner layer exists” w `docs/tests/EMCValidator.md:195`.

**Z21.** Szczelina w płaszczyźnie nie jest zgłaszana także: dla sieci innych niż zegary (np. `SPI_MOSI`, pary), dla zegara na warstwie wewnętrznej i gdy na zewnątrz leży mniej niż połowa długości zegara. Miejsce: `emc/clock_routing.rs:118-170`.

**Z22.** `ground-plane` nie zgłasza dwóch ani trzech niepołączonych kawałków tej samej masy (`maxIslands` 3) i nie pisze o nich w uwadze. Miejsce: `emc/ground_plane.rs:29,110-125`.

**Z23.** `return-path` zalicza przelotkę masy, która nie dotyka właściwych płaszczyzn: przelotka `GND` bez styku z wylewkami, a nawet `AGND`, w promieniu od przelotki sygnału zmienia `failed` na `passed`. Miejsce: `geo/returns.rs:56-82,162-197`, `emc/return_path.rs:38-48`. Źródło: TI SPRACP4A, 2.4.

**Z24.** `return-path` przy zmianie odniesienia z masy na zasilanie (stos F/GND/+3V3/B) zalicza samą przelotkę masy bez żadnego kondensatora na płytce, a przy kondensatorze 100 nF między +3V3 i GND tuż obok, z przelotką masy 1,56 mm dalej, daje `failed` i radzi dołożyć przelotkę masy. Rachunek: między płaszczyznami 60 Ω przy 30 MHz i 11–18 Ω przy 100 MHz, z kondensatorem 0,3 Ω i 0,6–1 Ω. Miejsce: `geo/returns.rs:22,57-83,162,181`. Źródła: `skills/pcbcraft/knowledge/routing.md:29`; TI SPRACP4A, 2.4; przeciwnie: skuteczność kondensatora maleje powyżej około 250 MHz.

**Z25.** `return-path` uznaje dwie warstwy za mające wspólne odniesienie, gdy dzielą dowolną sąsiednią płaszczyznę, bez pytania, która jest bliżej. Stos F/GND/sygnał/GND/+3V3/B z izolacją 0,1/0,55/0,11/0,55/0,1 mm, przejście z F na trzecią warstwę bez przelotki masy: `passed`, choć około 83 % prądu powrotnego musi zmienić płaszczyznę. Miejsce: `geo/returns.rs:71-83`. Źródło: `skills/pcbcraft/knowledge/stackup-impedance.md`.

**Z26.** Sygnał z napięciem w nazwie jest brany za zasilanie. `SPI_CLK_3V3`, `MCLK_1V8` dają `passed` w `board-edge`, `return-path` i `crosstalk` tam, gdzie `SPI_CLK` ma `failed`. W drugą stronę `decoupling` żąda kondensatora na sygnałach: na publicznej płytce `jetson-agx-thor-baseboard` 58 z 69 zgłoszeń na 54 sieciach, które nie są zasilaniem. Miejsce: `dom/net/roles.rs:5,55-64`. Źródło: `docs/tests/EMCValidator.md:179-180`.

**Z27.** Zegary i pary o zwykłych nazwach są pomijane bez uwagi: `SPICLK`, `DCLK`, `CLKOUT` nie są zegarami; `USBDP/USBDM`, `U1D+/U1D-`, `ETH_TXP/TXN`, `CANH/CANL`, `RS485_A/B`, `Net-(J1-D+)` nie są parami w `diff-pair-skew` (`passed` przy różnicy 53 ps). Miejsce: `dom/net/roles.rs:179-184,305-325`. Źródło: `docs/tests/EMCValidator.md:203`.

**Z28.** `switching-copper` pomija typowe nazwy węzła przełączającego: `VSW`, `PHASE`, `3V3_SW`, `SW_3V3`, `Net-(L1-Pad1)` dają `passed` przy 160–400 mm², a `SW`, `LX` `failed`. Nazw z napięciem nie da się przywrócić kluczem `nets`. Miejsce: `emc/switching_copper.rs:27`, `dom/net/roles.rs:189-204`, porównaj `dom/net/pins.rs:39`.

**Z29.** `switching-copper` liczy miedź ścieżki leżącej w strefie tej samej sieci dwa razy: 80 mm² fizycznej miedzi podaje jako 108 mm² i daje `failed`. Miejsce: `emc/switching_copper.rs:42-55`.

**Z30.** Opis cewki zawierający „shield” wyłącza ją z `converter-loop` i `inductor-leakage`; wzorzec pasuje też do „Unshielded”. Ten sam buck bez kondensatora wejściowego: `10uH` ostrzeżenie, `10uH Shielded` i `10uH Unshielded` `passed`. Miejsce: `emc/classify.rs:128-134`, `emc/converter_loop.rs:58-70`, `emc/inductor_leakage.rs:35-45`. Źródło: ADI AN-136.

**Z31.** `pair-impedance` ocenia średnią ważoną długością: linia w połowie 129 Ω i w połowie 62 Ω (albo 72 i 114 Ω) przechodzi z tolerancją 90 Ω ± 10 %. Zakres jest w uwadze. Miejsce: `emc/pair_impedance.rs:286-368`, `crates/application/src/field/impedance.rs:145-166`. Źródło: TI SLLA414A, 3.1.

**Z32.** `diff-pair-skew` nie liczy przelotek: para, w której tylko jedna linia przechodzi F→B→F, ma 0 ps, a pominięty składnik to około 11 ps na przejście przez 1,6 mm wobec progu 5 ps dla PCIe. Miejsce: `emc/diff_pair_skew.rs:42-99`. Źródło: TI SLAAE45.

**Z33.** `diff-pair-skew` sumuje całą miedź sieci: odgałęzienie 6 mm do punktu pomiarowego daje fałszywe 33 ps, a dwa równe odgałęzienia i różnice mogą się znosić i ukryć prawdziwe. Miejsce: `emc/diff_pair_skew.rs:42-49`.

**Z34.** Próg `failed` 5 ps dla HDMI nie wynika ze specyfikacji: przy zegarze TMDS 225 MHz nadajnik może mieć 66 ps, odbiornik 178 ps. Miejsce: `emc/diff_pair_skew.rs:90`. Źródło: TI HDMI Design Guide.

**Z35.** `via-stitching` próbkuje miedź co 2 mm od narożnika obwiedni, więc wynik zależy od położenia: ta sama geometria raz 13,6 mm i `passed`, po obrocie o 180° 15,0 mm i ostrzeżenie przy limicie 14,29 mm (prawdziwa odległość 14,99 mm). Miejsce: `emc/via_stitching.rs:16-18,104-139`.

**Z36.** `via-stitching` stosuje λ/20 do odległości najdalszej miedzi od przelotki, a reguła dotyczy odstępu przelotek, więc kod jest za łagodny: siatka 20 mm przechodzi przy λ/20 = 14,3 mm. Miejsce: `emc/via_stitching.rs:32,58,108`. Źródła: JLCPCB „Via Stitching in PCB Design”.

**Z37.** Domyślne 500 MHz w `via-stitching` nie zmienia się, gdy `product.radio` podaje 2,4 GHz (λ/20 to wtedy 2,9–3 mm), i wynik o tym nie mówi. Miejsce: `emc/via_stitching.rs:32`.

**Z38.** `cavity-resonance` podaje te same częstotliwości dla dwóch płaszczyzn, które w rzucie w ogóle się nie pokrywają, bo bierze obrys całej płytki. Miejsce: `emc/cavity.rs:27-75`, `geo/planes.rs:9-31`. Źródło: LearnEMC, kalkulator rezonansu.

**Z39.** `cavity-resonance` liczy z prostokąta opisanego równoległego do osi: płytka 60 × 40 mm obrócona o 30° ma 993 zamiast 1191 MHz. Miejsce: `emc/cavity.rs:32-33`.

**Z40.** `stackup` daje `failed` popularnemu układowi sześciu warstw S/GND/S/S/+3V3/S, a z dwiema masami tylko ostrzega. Miejsce: `emc/stackup.rs:46-68`. Bez źródła publicznego.

**Z41.** Warstwa z wylewką na 25–26 % płytki liczy się jako płaszczyzna w `stackup` i `return-path` i może dać fałszywy `passed`. Miejsce: `emc/stackup.rs:25`, `geo/returns.rs:22`.

**Z42.** `board-edge` dopuszcza zegar 0,6 mm od krawędzi (3h przy h = 0,2 mm), a zalecenia dla szybkich ścieżek są większe; dokumentacja nie podaje pochodzenia progu. Miejsce: `emc/board_edge.rs:36`. Źródło: TI SPRACP4A, 2.6.

**Z43.** Wpis kwarcu (`Y1`) w `product.frequencies` nie włącza reguł zegara, choć `skills/pcbcraft-certification/settings.md:70` mówi „a clock by the net or by the crystal”. `SYSCK: …` ostrzega, `Y1: …` `passed`. Miejsce: `emc/clock_routing.rs:124-131`.

## C. Symulacje obwodów i odporność

**Z44.** `FrequencyResponse` liczy 200 punktów na dekadę i interpoluje, więc wąski szczyt wypada między punktami: przy dobroci 150 wzmocnienie na sprawdzanej harmonicznej −5,98 dB zamiast 0 dB (`passed` przy limicie −3 dB); przy dobroci 100 szczyt zaniżony do 3 dB, a wynik zależy od `from`. Miejsce: `val/frequency_response.rs:25-30,219-236`, `dom/circuit/response.rs:82-111`. Podaj zależność błędu od dobroci i oceń, jaka dobroć jest realistyczna.

**Z45.** `docs/tests/PortImmunity.md:50` podaje prąd zwarcia 8/20 µs dla 2, 12 i 42 Ω, a model daje 8/20 µs tylko dla 2 Ω (12 Ω: około 2,7/22 µs, 42 Ω: około 1,5/12–14 µs). Sam model jest zgodny z normą. Źródła: IEC 61000-4-5:2014 (kopia ITU, tab. 4–8), ST AN4275.

**Z46.** `PortImmunity` liczy domyślnie 3 z 75 impulsów serii i zalicza na tej podstawie napięcie i energię; o narastaniu jest tylko uwaga. Próby: wejście 24 V z diodą i 2,2 µF, limit 36 V, 5 mA, 500 V: 27,2 V `passed`, przy 75 impulsach i 100 kHz 61 V `failed`; energia 0,552 mJ wobec 13,8 mJ przy progu 1 mJ. Miejsce: `crates/application/src/circuit/disturb.rs:14-23,132-155`, `val/port_immunity.rs:340-355,426-456`. Źródła: TI SBAA548A; EN 301 489-1 V2.2.3, 9.4.

**Z47.** Uwaga „and further in a whole burst” pojawia się także przy `pulses: 75`, czyli po całej serii. Miejsce: `val/port_immunity.rs:454`.

**Z48.** `port-protection`, `docs/product.md:28` i `EMCValidator.md:212` wiążą udar wyłącznie z kablem dłuższym niż 30 m. Źródła mówią inaczej: IEC 61000-6-1:2005 (port sygnałowy: brak udaru; port DC: ±0,5 kV bez warunku długości, z wyjątkami), IEC 61000-6-2:2005 (sygnałowy: powyżej 30 m), EN 301 489-1 V2.2.3, 9.8 (port sieci przewodowej: kabel zewnętrzny bez progu długości, wewnętrzny powyżej 30 m). Miejsce: `emc/port_protection.rs:46-49,135-145`. Sprawdź, czy da się dotrzeć do tabel z wydań 2016.

**Z49.** Brakuje impulsu 10/700 µs, wymaganego przez EN 301 489-1, 9.8.2.1 dla symetrycznych portów z kablem na zewnątrz, a `skills/pcbcraft-certification/tests.md:25-31` zaleca dla linii wychodzącej z budynku 42 Ω bez zastrzeżenia. Miejsce: `dom/circuit/disturbance.rs:81-107,217-232`.

**Z50.** `skills/pcbcraft-certification/tests.md:40-45` każe wyznaczać dopuszczalną energię TVS jako moc szczytową dla 20 µs razy 20 µs, co ma być błędne (prostokąt 20 mJ, trójkąt 10 mJ dla 1 kW). Oceń, ile naprawdę wynosi błąd dla kształtu 8/20 µs i 10/1000 µs. Źródła: ST TN1517; ST AN „Transil clamping protection mode”.

## D. Radio i RED

**Z51.** `exposure-distance` używa wzoru pola dalekiego już od λ/(2π) (2 cm przy 2,4 GHz), a to nie jest granica pola dalekiego; brak rozmiaru anteny w danych. Miejsce: `dom/radio.rs:19-44`, `val/radio_integration/power.rs:226-264`. Źródła: ITU-T K.91, ITU-R BS.1698-1. Oceń wielkość błędu dla małej anteny na płytce i dla dużej.

**Z52.** Dwa nadajniki pracujące jednocześnie są oceniane osobno: dwa razy 35 dBm w 20 cm daje sumę 1,26 limitu i `passed` z uwagą. Miejsce: `val/radio_integration/power.rs:208-269`. Źródło: 1999/519/WE, zał. IV. Oceń też realistyczne moce.

**Z53.** `antenna-keep-out` pomija stronę modułu, gdy strefy zakazu po obu stronach płytki mają różny obrys: F.Cu 32–50 mm wobec B.Cu 30–50 mm, ścieżka CLK w strefie: `passed`, a `kicad-cli pcb drc` zgłasza naruszenie. Miejsce: `val/radio_integration/antenna.rs:169-222`.

**Z54.** `radiated-power` nie uwzględnia kilku torów nadawczych ani zysku z formowania wiązki, a dokumentacja `product.radio` nie mówi, czy `power` dotyczy toru, czy sumy: 17 dBm na tor, 2 tory, 2 dBi: program 19 dBm, według normy 22 dBm (z wiązką 25) przy limicie 20. Miejsce: `dom/radio.rs:14-16`, `val/radio_integration/power.rs:86-124`, `docs/product.md:31`. Źródło: EN 300 328 V2.2.2, 5.4.2.2.1.2.

**Z55.** Przykład gęstości widmowej mocy w `docs/tests/SpectrumLimits.md:110` (limit 10 dBm, szerokość 1 MHz) porównuje pojedyncze punkty, a norma wymaga określonej procedury (sumowanie w oknie 1 MHz albo RMS z RBW 1 MHz). Miejsce: `dom/spectrum/comparison.rs:162-180`. Źródło: EN 300 328 V2.2.2, 4.3.2.3 i 5.4.3.2.1.

## E. Dokumentacja

**Z56.** `skills/pcbcraft/knowledge/emc-design.md:18`: „5 MHz with 1 ns edges is worse than 50 MHz with 4 ns” jest odwrotne o 8–18 dB według obwiedni trapezu. Sprawdź dokładne brzmienie i kontekst zdania.

**Z57.** Dokumentacja powołuje się na IEC 61000-4-2:2008 i 61000-4-29:2000, a są nowsze wydania (2025 i lipiec 2026). Normy zharmonizowane odwołują się nadal do starszych. Miejsce: `skills/pcbcraft-certification/tests.md:33`, `docs/tests/PortImmunity.md`.

**Z58.** `compliance-eu.md`, wiersz o narażeniu na pola: nie wymienia cytowanej pod RED normy EN 50566:2017 z A1:2023 i A2:2025 dla urządzeń noszonych (decyzja (EU) 2026/2003).

## F. Braki wobec deklaracji

**Z59.** Nie ma testu ani uwagi o zaburzeniach przewodzonych RF (IEC 61000-4-6), wymaganych na tych samych portach z kablem powyżej 3 m co serie impulsów.

**Z60.** Narzędzie nie szacuje emisji kabla od prądu współbieżnego, choć zna częstotliwości i długości kabli (5 µA w metrowym kablu przy 100 MHz to około 36 dBµV/m w 10 m wobec limitu 30 klasy B).

**Z61.** Żadna reguła nie podaje, ile zegarów, par, szyn i portów rozpoznała, więc `passed` bywa pusty.

**Z62.** `PortImmunity` podaje serię impulsów na jedną linię względem masy płytki; sprzężenia klamrą na cały kabel (współbieżnego) nie ma.

## G. Podejrzenia zgłoszone bez dowodu

**Z63.** Progi `decoupling` 5 i 8 mm, `io-filtering` 25 mm, `inductor-leakage` 15 i 8 mm, `minFill` 0,6 i promień `return-path` nie mają podanego pochodzenia; 25 mm to dużo wobec 10 mm z własnej wiedzy narzędzia.

**Z64.** `esd-path` ostrzega na każdej płytce 1,6 mm z jedną przelotką przy zacisku, bo 1,6 > 1,5 mm.

**Z65.** Wysokość dielektryka to odległość do następnej warstwy, także gdy nie jest ona płaszczyzną, więc 3h w `crosstalk` i `board-edge` może być za małe. Miejsce: `emc/model.rs` (`dielectric_mm`).

**Z66.** Zapad DC jest modelowany jako zwarcie przez małą rezystancję; IEC 61000-4-29 zna też przerwę o dużej impedancji. Miejsce: `dom/circuit/disturbance.rs`.

**Z67.** Domyślne 100 pF klamry dla serii impulsów to dolny koniec zakresu 100–1000 pF.

**Z68.** `SpectrumLimits` nie pyta o czas przebywania ani liczbę przemiatań, więc ślad może nie złapać emisji przerywanej.

## H. Twierdzenia, że coś jest poprawne

**P01.** Przebieg ESD: przy 4 kV około 14,9 A, 0,8 ns, 8,0 A w 30 ns, 4,0 A w 60 ns (`dom/circuit/disturbance.rs`).

**P02.** Impuls serii 5/50 ns, 50 Ω, 75 impulsów w całej serii.

**P03.** Udar 1,2/50 µs i sprzężenia 18 µF, 9 µF + 10 Ω, 0,5 µF + 40 Ω dają właściwe amplitudy.

**P04.** 0 dBm = 106,99 dBµV przy 50 Ω i przeliczenia jednostek w `dom/spectrum/level.rs`.

**P05.** Porządek detektorów w `dom/spectrum/mod.rs:42-52` (szczytowy ≥ quasi-peak ≥ średnia, RMS ≥ średnia, quasi-peak wobec RMS nierozstrzygalne).

**P06.** Granice korekty pasma od 0 do 20·log10(B2/B1) są poprawne i ostrożne.

**P07.** Interpolacja limitu względem log f, schodki limitu i wykrywanie luk w śladzie działają poprawnie w zwykłym użyciu.

**P08.** λ/20 = 14,29 mm (500 MHz, εr 4,4) i 57 mm (25 MHz × 5).

**P09.** Wzór rezonansu płaszczyzn jest poprawny dla pełnego prostokąta.

**P10.** Opóźnienia 5,5 ps/mm na zewnątrz i 7 ps/mm wewnątrz są dobrym przybliżeniem.

**P11.** 0,7 nH/mm ścieżki lub przelotki, 1 nH/mm pętli, 2 A w 5 ns na 6 nH = 2,4 V, 1 nH dodaje 30–40 V przy 8 kV.

**P12.** Impedancja par i indukcyjność ścieżek liczone przez program zgadzają się z niezależnym rachunkiem (kilka procent).

**P13.** EIRP jednego toru, gęstość mocy, natężenie pola i poziomy 1999/519/WE (10 W/m², 61 V/m od 2 GHz).

**P14.** 8 kV × 150 pF = 1,2 µC, czyli 1,2 V na 1 µF.

**P15.** Stan prawny w `compliance-eu.md`: EN 300 328 V2.2.2, EN 301 893 V2.2.1 (V2.1.1 do 15.05.2028), EN 303 687, EN 18031, brak cytowania EN 62311 i 62479, EN 55032/55035 pod dyrektywą EMC.

**P16.** Wzory na wartość skuteczną i energię w `dom/circuit/transient.rs:97-110,294-309` są dokładne przy interpolacji liniowej.

**P17.** Kryterium linii elektrycznie długiej tr·c/(2√εr) i 15 mm dla USB 480 Mb/s.
