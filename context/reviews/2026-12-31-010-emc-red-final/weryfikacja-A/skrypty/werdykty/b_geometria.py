R, L, C, S = "uruchomienie", "lektura", "rachunek", "zrodlo"
W("Z07", "potwierdzony", "blad-implementacji", "srednia", f"{R} {C} {L}",
  "1×12 mm failed, 3×4 mm passed, 20×4,5 mm (90 mm) passed, także gdy pocięta jest tylko jedna z sieci. Własna statystyka na 19 płytkach KiCada: 1218 par sieci obok siebie ≥5 mm (odstęp poniżej progu testu), 192 = 15,8 % bez wspólnego odcinka 5 mm",
  "ADI AN-333 niedostępne (serwer odrzucił pobranie); dokumentacja EMCValidator, wiersz crosstalk, opisuje „parallel tracks … for at least minParallelMm”, nic o jednym odcinku",
  "Odsetek zależy od definicji pary i progu odstępu; u mnie 15,8 % zamiast 14,5 %, ten sam rząd.",
  "Sprzężenie zależy od sumy długości, a nie od podziału na odcinki. KiCad dzieli ścieżki przy każdym łuku, zmianie szerokości i odgałęzieniu, więc to zwykły przypadek.",
  "Zsumować `overlap` wszystkich odcinków danej pary sieci na warstwie (bez filtru długości pojedynczej ścieżki) i dopiero sumę porównać z `minParallelMm`.")
W("Z08", "potwierdzony", "udokumentowane-ograniczenie", "srednia", f"{R} {L}",
  "odstęp 0,10 mm na 90 mm na In2.Cu: passed, bez uwagi; ten sam układ na F.Cu: ostrzeżenie",
  "docs/tests/EMCValidator.md, crosstalk: „Parallel outer-layer tracks”",
  "Ograniczenie jest zapisane w dokumentacji; brakuje go tylko w wyniku.",
  "Od sześciu warstw szybkie sieci zwykle leżą wewnątrz, a tam przesłuch między równoległymi ścieżkami jest taki sam jak na zewnątrz.",
  "Objąć regułą wszystkie warstwy (h do bliższej płaszczyzny) albo dać uwagę „inner layers were not looked at”.")
W("Z09", "czesciowo", "blad-metody", "srednia", f"{R} {C} {S}",
  "Metoda momentów, w 0,2, odstęp 0,41, h 1,5: Lm/L 0,40, Cm/C 0,35, przesłuch zbliżny nasycony 19,4 % (−14 dB); granica 3h = 0,61 mm przy h 0,2: 1,7 % (−35 dB). Nasycenie dopiero od około 88 mm (zbocze 1 ns); na 30 mm 6,6 %, na 5 mm 1,1 %; przy zboczu 4 ns na 30 mm 1,6 %. Próg programu: 0,39 mm ostrzega, 0,41 mm przechodzi",
  "LearnEMC 29.09.2025: 3H daje zwykle ≤ −20 dB, reguła 3W „misleading”; TI SCAA082A 1.4 i 2: odstęp co najmniej 2W, w podsumowaniu 2–3W (źródło przeciwne)",
  "Lm/L wychodzi 0,40, nie 0,44. 19–22 % dotyczy długich odcinków lub bardzo szybkich zboczy; krótsze mają proporcjonalnie mniej.",
  "Dla h = 1,5 mm reguła 3W nie ogranicza przesłuchu do poziomu, który reguła 3h daje na czterech warstwach. Jest jednak udokumentowana i popularna, a 4,5 mm odstępu na dwóch warstwach byłoby niewykonalne.",
  "Zostawić próg 2W, ale dla dwóch warstw podawać szacowany przesłuch lub ostrzegać dopiero od długości zależnej od `riseTimeNs`; w dokumentacji napisać, że 3W przy 1,5 mm zostawia do około 20 %.")
W("Z10", "potwierdzony", "blad-implementacji", "srednia", f"{R} {L}",
  "C1 DNP: decoupling passed, usunięty: failed; TVS DNP: io-filtering passed, esd-path ocenia go jak zamontowany, port-protection failed (poprawnie)",
  "dokumentacja EMCValidator: „Capacitors that are not fitted … do not count” tylko dla converter-loop; skills/pcbcraft-certification/results.md:34", "",
  "Części DNP są zwykłe (warianty, miejsca na filtr), a trzy testy liczą je jako obecne, podczas gdy dwa inne nie.",
  "W modelu EMC odfiltrować części niemontowane raz, przy budowie listy `parts` (z zachowaniem ich padów jako miedzi).")
W("Z11", "potwierdzony", "blad-metody", "srednia", f"{R} {C}",
  "22 pF: passed (10 MHz: 723 Ω; 100 nF: 0,16 Ω); 100 µF przy pinie i 100 nF 63 mm dalej: passed; samo 100 µF: ostrzeżenie",
  "dokumentacja: jedyna kontrola wartości to `hfMaxUf` (brak małego kondensatora na szynie)", "",
  "Wartość 22 pF na szynie jest rzadką pomyłką, ale duży kondensator przy pinie i mały daleko to częsty układ. Od dołu wartość nie jest sprawdzana wcale.",
  "Najbliższy kondensator liczyć tylko z wartości od około 10 nF do `hfMaxUf` (gdy wartość jest czytelna); inne pominąć lub dać uwagę.")
W("Z12", "potwierdzony", "blad-metody", "srednia", f"{R} {S}",
  "8 kV, układ jako diody z 1 Ω: bez ochrony 29,7 A, 1,16 µC, 15,7 µJ; koralik 120R 23,4 A, 600R 17,8 A, 2200R 15,9 A, 600R nasycony do 10 % 26,2 A; ładunek i energia bez zmian; TVS 9,4 A i 0,52 µC; HBM 2 kV: 1,33 A, 0,20 µC. Zmiana rezystancji układu 0,5–20 Ω nie zmienia wniosku. Program: koralik 120R i 2200R passed, dławik 10uH ostrzeżenie",
  "TI SLAA530B 2.3.1: „Small SMD passive components usually do not provide good protection against direct 8-kV IEC pulses”, a zarazem „Use ferrite beads to attenuate EMI and ESD”",
  "Drobna korekta liczb: 1,16 µC i 23–16 A.",
  "Koralik w szeregu nie ma dokąd odprowadzić ładunku, więc zmniejsza tylko pierwszy szczyt. Uznanie go za wystarczający w teście, który ma szukać pinów bez ochrony, jest błędne; wymaga wypełnionego `product.ports`.",
  "W `port-protection` koralik i dławik bez elementu do masy traktować jak rezystor szeregowy: ostrzeżenie zamiast `passed`.")
W("Z13", "potwierdzony", "blad-metody", "srednia", f"{R} {S}",
  "8 kV, układ z 1 Ω, C 100 nF (ESL 1 nH): R10 potem C przy układzie 14,8 A i 0,94 µC w układ; C przy złączu potem R10: 3,06 A, 0,92 µC; R100: 11,5 A/0,94 µC wobec 0,35 A/0,36 µC. Układ z 5 Ω: 5,8 i 4,5 A, z 20 Ω: 1,7 i 1,3 A; ładunek nadal około 0,84 µC. Obie kolejności: passed",
  "ST AN5612: „A resistor of several kΩ can effectively protect an I/O”, kondensator ≥100 nF przy złączu z małą indukcyjnością; TI SLAA530B 2.3.3 i tab. 5-1: 39 Ω bez poprawy (2,5/3,0 kV), 1 kΩ zatrzask dopiero powyżej 12 kV",
  "Prąd szczytowy zależy mocno od rezystancji układu i ESL kondensatora (u mnie 1,3–14,8 A). Pewne jest co innego: 70–80 % ładunku trafia w układ, bo 100 nF ładuje się do napięcia, przy którym przewodzą diody.",
  "Komentarz „the small rest” jest nieprawdziwy dla 10 Ω. Kolejność i wartość R mają duże znaczenie, a program ich nie rozróżnia.",
  "Wymagać kondensatora po stronie złącza i R ≥ około 100 Ω (albo C ≥ 1 µF); w innym wypadku ostrzeżenie z szacowanym prądem.")
W("Z14", "potwierdzony", "blad-implementacji", "niska", f"{R} {L}",
  "10 kΩ, 10 Ω i rezystor o nieczytelnej wartości do +3V3 bez żadnego kondensatora: passed; 0 Ω: ostrzeżenie",
  "docs/tests/EMCValidator.md, port-protection: wymagane 100 nF do masy", "",
  "Szyna bez kondensatora jest w praktyce rzadka i zwykle wyłapie ją `decoupling`, a rezystor podciągający 10 kΩ sam ogranicza prąd.",
  "Przy przejściu na sieć zasilania sprawdzać, czy ma ≥100 nF do masy, tak jak dla innych sieci.")
W("Z15", "potwierdzony", "blad-implementacji", "niska", f"{R} {L}",
  "R10 + C o wartości „GRM155R61”: passed bez uwagi; z 10 pF: ostrzeżenie „up to 7.5 kV”", "", "",
  "Numer części w polu wartości zdarza się, ale rzadziej niż pojemność. Brak danych jest traktowany jak spełnienie warunku.",
  "Nieczytelną wartość zgłaszać ostrzeżeniem „value of C1 unknown”.")
W("Z16", "potwierdzony", "blad-implementacji", "niska", f"{R} {L}",
  "R1=0R, R2=10k: ostrzeżenie; R1=10k, R2=0R: passed", "", "",
  "Zależność od oznaczeń jest rzeczywista, ale równoległe 0 Ω i 10 kΩ na linii portu to rzadki układ.",
  "Zapamiętywać w `seen` sieć razem z najlepszą (najmniejszą) rezystancją drogi i wracać, gdy znajdzie się mniejszą.")
W("Z17", "potwierdzony", "blad-implementacji", "niska", f"{R} {L}",
  "FB1=0R: io-filtering i port-protection passed; ta sama część jako R1=0R: failed/ostrzeżenie", "classify.rs:83: wystarcza prefiks FB", "",
  "0R w miejscu koralika bywa stosowane w prototypach, w produkcie rzadziej. Program ma już w obwodach regułę, że 0R to przewód.",
  "W `is_filter` odrzucić część, której wartość czyta się jako 0 Ω.")
W("Z18", "potwierdzony", "blad-implementacji", "niska", f"{R} {L}",
  "sam 1 MΩ, samo 4,7 nF DNP i 1 MΩ DNP: passed; brak części: failed", "dokumentacja: „the shield of the port has to lead to ground”", "",
  "1 MΩ bez kondensatora nie jest drogą dla prądu ESD ani w.cz. Zwykłe układy (0 Ω, 1 MΩ równolegle z 4,7 nF, połączenie wprost) są oceniane dobrze.",
  "Liczyć tylko części montowane i wymagać połączenia wprost, R ≤ kilku omów albo C ≥ około 1 nF.")
W("Z19", "potwierdzony", "opis", "niska", f"{R} {L}",
  "stan passed z uwagą „no pin was looked at…”; na 17 z 17 ocenionych płytek KiCada passed; `harmonic-limits` bez danych ma stan skipped",
  "docs/tests/EMCValidator.md: „Without product.ports it judges nothing and says so”", "Zachowanie jest opisane w dokumentacji i w uwadze wyniku.",
  "Nie ma fałszywej oceny, ale kto patrzy tylko na stan (JSON, CI), widzi zielone zaliczenie testu, który się nie odbył.",
  "Zwracać `skipped` z tym samym tekstem, tak jak `harmonic-limits`.")
W("Z20", "potwierdzony", "udokumentowane-ograniczenie", "wysoka", f"{R} {L} {S}",
  "zegar 60 mm nad szczeliną 2×45 mm, nad przeciętą masą i całkiem bez masy: clock-routing passed bez uwagi; ostrzega dopiero ground-plane przy wypełnieniu <60 %",
  "TI SCAA082A 1.6: szczelina w masie zwiększa pętlę i promieniowanie; dokumentacja: „when an inner layer exists”; skill certyfikacji odsyła do skryptu plane-gaps",
  "Skrypt `plane-gaps` z podaną siecią wykrywa szczelinę i brak masy także na dwóch warstwach, ale trzeba go uruchomić osobno.",
  "Płytki dwuwarstwowe są najczęstsze, a na nich masa pod zegarem jest niemal zawsze przecięta ścieżkami. Test o nazwie `clock-routing` pomija dokładnie ten przypadek i niczego nie dopisuje do wyniku.",
  "Liczyć przerwy (ten sam kod co dla warstwy sąsiedniej) także względem przeciwnej warstwy na płytkach dwuwarstwowych; do tego czasu dodać uwagę „the ground below was not checked on two layers”.")
W("Z21", "potwierdzony", "udokumentowane-ograniczenie", "srednia", f"{R} {L}",
  "4 i 6 warstw: zegar na F.Cu nad szczeliną: ostrzeżenie; SPI_MOSI, para USB, zegar na In2 między dwiema przeciętymi płaszczyznami oraz zegar z 48 % długości na F.Cu: passed",
  "dokumentacja opisuje warunek `outerFraction` 0,5 i tylko sieci zegarowe; TI SPRACP4A 2.4: dotyczy każdej szybkiej ścieżki", "",
  "Najgroźniejsze przejścia dotyczą też par i linii danych. Istnieje osobny skrypt `plane-gaps`, lecz wynik testu do niego nie odsyła.",
  "Sprawdzać przerwy niezależnie od `outerFraction` i warstwy, także dla rozpoznanych par.")
W("Z22", "potwierdzony", "udokumentowane-ograniczenie", "niska", f"{R} {L}",
  "2 i 3 niepołączone kawałki: passed bez uwagi; 4: failed", "dokumentacja: `maxIslands` 3", "",
  "Próg jest świadomy. Niepołączone kawałki tej samej sieci z padami zgłasza też DRC KiCada jako brak połączenia.",
  "Podawać liczbę kawałków w uwadze, gdy jest większa od 1.")
W("Z23", "potwierdzony", "blad-implementacji", "niska", f"{R} {L}",
  "brak przelotki: failed; przelotka GND bez styku z wylewkami albo AGND 0,8 mm obok: passed",
  "TI SPRACP4A 2.4: przelotki mają zszywać obie płaszczyzny odniesienia", "",
  "Przelotka GND bez styku z miedzią GND jest błędem, który pokaże DRC. Częstszy jest wariant z AGND/PGND na płytkach z dzieloną masą.",
  "Wymagać, by przelotka należała do sieci obu płaszczyzn odniesienia i dotykała ich wylewek.")
W("Z24", "potwierdzony", "blad-metody", "wysoka", f"{R} {C} {L} {S}",
  "F/GND/+3V3/B: przelotka GND 0,8 mm bez kondensatora: passed; 100 nF 1 mm obok i przelotka 1,56 mm: failed z radą dołożenia przelotki GND 0,80 mm. Płaszczyzny co 1,1 mm: 50×50 mm 60 Ω przy 30 MHz i 18 Ω przy 100 MHz, 100×80 mm 19 i 5,6 Ω, 160×100 mm 9 i 2,8 Ω; 100 nF z 0,8–2,5 nH: 0,1–0,4 Ω przy 30 MHz, 0,5–1,6 Ω przy 100 MHz, 2,5–7,9 Ω przy 500 MHz",
  "własna wiedza narzędzia routing.md:29: „Ground → power: 100 nF … A ground via cannot do it”; TI SPRACP4A 2.4: przelotki masy dla dwóch mas",
  "60 Ω i 18 Ω dotyczą płytki około 50×50 mm; dla większej impedancja jest odpowiednio mniejsza. Powyżej kilkuset MHz przewaga kondensatora znika i pomagają oba środki słabo.",
  "SIG/GND/PWR/SIG to zwykły stos czterowarstwowy, a przejście z F.Cu na B.Cu zmienia tam odniesienie z masy na zasilanie. Test zalicza środek, który nie działa, i odrzuca ten, który działa; przeczy przy tym własnemu poradnikowi.",
  "Gdy płaszczyzny odniesienia mają różne sieci, szukać w promieniu kondensatora (≥10 nF, montowany) między tymi sieciami zamiast przelotki masy i tak sformułować radę.")
W("Z25", "potwierdzony", "blad-metody", "srednia", f"{R} {C} {L}",
  "izolacja 0,1/0,55/0,11/0,55/0,1: przejście F→In2: passed („no signal via changes its reference plane”); udział bliższej płaszczyzny 0,55/(0,55+0,11) = 83 %",
  "skills/pcbcraft/knowledge/stackup-impedance.md:19: trzecia warstwa tanich płytek sześciowarstwowych leży 0,1–0,2 mm od czwartej, a 0,4–0,55 mm od drugiej i wraca czwartą", "",
  "Podział prądu między płaszczyzny jest odwrotnie proporcjonalny do odległości, więc przy takim stosie wspólna warstwa odniesienia jest tylko formalna. Dotyczy zwykłych tanich stosów sześciowarstwowych.",
  "Za wspólną uznawać płaszczyznę tylko, gdy przejmuje co najmniej około połowy prądu na obu warstwach (udział liczony z odległości).")
W("Z26", "potwierdzony", "blad-implementacji", "srednia", f"{R} {L}",
  "SPI_CLK: board-edge, return-path, crosstalk failed; SPI_CLK_3V3, MCLK_1V8, I2C_SCL_3V3: wszystkie trzy passed (clock-routing nadal ostrzega). decoupling żąda kondensatora na I2C_SDA_3V3 i UART_TX_1V8. Płytka demonstracyjna KiCada z modułem Jetson (jetson-agx-thor-baseboard), ustawienia domyślne: decoupling failed, 69 zgłoszeń, z tego 58 na 54 sieciach, które nie są zasilaniem (34 sygnały lub ustawienia: I2C, UART, VSYNC, ISET, IRQ…; 20 węzłów SW/BOOT/PHASE przetwornic); dalsze 2 na sieci ~{VDDIN_PWR_BAD}",
  "docs/tests/EMCValidator.md:179–180 opisuje regułę: nazwa z tokenem napięcia jest szyną, wyjątek dla słów sterujących (EN, PG, SENSE…)", "",
  "Przyrostek napięcia jest zwykły na płytkach z translatorami poziomów. Wyjątki obejmują sygnały sterujące, ale nie zegary, magistrale ani TX/RX.",
  "Do listy słów, które czynią z nazwy sygnał, dodać słowa zegarów, magistral i par (CLK, SCK, SDA, SCL, MOSI, MISO, TX, RX, RST, INT…); dodatkowo uznać za sygnał sieć bez pinu power_in.")
W("Z27", "potwierdzony", "blad-implementacji", "srednia", f"{R} {L}",
  "Nie są zegarami: SPICLK, DCLK, CLKOUT, PCLK, SWCLK, CLKIN, TCK, MDC, XI (CLK_OUT, SPI1_SCK, RMII_REF_CLK są). Nie są parami przy różnicy 52,8 ps: USBDP/USBDM, U1D+/U1D-, ETH_TXP/TXN, CANH/CANL, CAN_H/CAN_L, RS485_A/B, HDMI_TX0P/N, USB_DP1/DM1, USB_DP_R/DM_R, Net-(J1-D+)",
  "docs/tests/EMCValidator.md:203 i wiersz clock-routing podają listy końcówek i nazw",
  "Reguła nazw jest opisana; brakuje informacji w wyniku. Dla CAN i RS-485 różnica 53 ps nie ma znaczenia, więc skutek dotyczy głównie USB, Ethernetu i HDMI; dodatkowo takie pary dostają fałszywe ostrzeżenie `crosstalk`.",
  "`Net-(J1-D+)` to nazwa, którą KiCad nadaje sam, a nazwy bez podkreślenia są powszechne w kartach katalogowych.",
  "Rozpoznawać końcówki P/N, H/L, +/- także bez podkreślenia, gdy istnieje sieć o takiej samej nazwie z drugą końcówką; dla zegarów przyjąć tokeny kończące się na CLK/SCK. W uwadze podać, ile par i zegarów znaleziono.")
W("Z28", "potwierdzony", "blad-implementacji", "srednia", f"{R} {L}",
  "200 mm²: SW, LX, PH, SW_NODE, BUCK_SW, Net-(U1-SW) failed; VSW, PHASE, PHASE_A, 3V3_SW, SW_3V3, Net-(L1-Pad1) passed. Z `nets`: VSW, PHASE i L1 zadziałały, 3V3_SW i SW_3V3 nadal passed",
  "dokumentacja: „neither does a rail such as VBAT_SW”; dom/net/pins.rs zna PHASE jako nazwę pinu",
  "Net-(L1-Pad1) jest rzadsze: KiCad woli nazwę z nazwanego pinu, zwykle Net-(U1-SW), którą test zna.",
  "PHASE i VSW stoją w kartach wielu przetwornic, a `converter-loop` rozpoznaje przecież węzeł po pinie układu.",
  "Węzeł brać także z rozpoznania `converter-loop` (sieć między pinem SW/LX/PH/PHASE a dławikiem); jawny wpis w `nets` ma mieć pierwszeństwo przed regułą zasilania.")
W("Z29", "potwierdzony", "blad-implementacji", "niska", f"{R} {L}",
  "strefa 10×8 mm: 80,0 mm² (ostrzeżenie); z dwiema ścieżkami w środku: 108,0 mm² (failed)", "", "",
  "Podwójne liczenie jest rzeczywiste, ale zmienia stan tylko blisko progu.", "Odcinki leżące w wypełnieniu tej samej sieci i warstwy pomijać (albo liczyć pole sumy kształtów).")
W("Z30", "potwierdzony", "blad-implementacji", "niska", f"{R} {L}",
  "buck bez kondensatora wejściowego: 10uH ostrzeżenie w converter-loop i failed w inductor-leakage (6 mm od Y1); „10uH Shielded” i „10uH Unshielded”: oba testy passed bez uwagi",
  "classify.rs:128–134: słowo SHIELD wyłącza dławik; ADI AN-136 niedostępne",
  "Działa na wartość i nazwę obudowy; w bibliotece dławików KiCada żadna obudowa nie ma „shield” w nazwie, więc potrzebny jest opis wpisany przez użytkownika.",
  "Ekranowany dławik nadal tworzy przetwornicę, więc pominięcie całej pętli jest błędem. „Unshielded” pasuje do wzorca odwrotnie do znaczenia.",
  "W `converter-loop` użyć osobnej reguły bez słowa SHIELD; w `inductor-leakage` wykluczyć UNSHIELD i NON-SHIELD.")
W("Z31", "potwierdzony", "udokumentowane-ograniczenie", "niska", f"{R} {C} {S}",
  "Elmer: połowa 0,15/0,20 mm i połowa 0,30/0,15 mm: średnia 98,8 Ω, zakres 83–115 Ω: passed przy 90 ± 10 %; wstawka 4 mm o 61 Ω w linii 104 Ω: średnia 98,8 Ω: passed. Połowa 0,1/0,3 i połowa 0,4/0,2: 109,8 Ω: ostrzeżenie",
  "dokumentacja: „The number is the mean along the line”; TI SLLA414A 3.1 mówi o tolerancji impedancji ścieżek, a w 3.x o unikaniu nieciągłości, bez definicji średniej",
  "Zakres jest w uwadze, więc wynik nie ukrywa rozrzutu. Cytowany punkt TI nie rozstrzyga, czy oceniać średnią.",
  "Długie odcinki o różnej impedancji odbijają, więc sama średnia nie wystarcza. Para prowadzona połowę drogi inną geometrią zdarza się rzadko, a krótkie zwężenia średnia słusznie łagodzi.",
  "Ostrzegać także, gdy odcinek dłuższy niż próg „krótkiej linii” (15 mm dla USB) jest poza tolerancją.")
W("Z32", "potwierdzony", "brak-funkcji", "niska", f"{R} {C} {S}",
  "para F wobec F→B→F: 0 ps, passed; pominięte 1,6 mm × 7 ps/mm = 11 ps na przejście, próg PCIe 5 ps",
  "TI SLAAE45: „Vias also increase the trace length” i liczba przelotek na obu liniach ma być równa; dopuszczalna różnica w parze PCIe 5 mil (około 0,9 ps)", "",
  "Przelotki tylko na jednej linii pary szybkiej to błąd projektowy, który jest rzadki.",
  "Doliczać długość beczki między używanymi warstwami × `innerPsPerMm` albo ostrzegać o różnej liczbie przelotek.")
W("Z33", "potwierdzony", "blad-metody", "niska", f"{R} {L}",
  "odgałęzienie 6 mm na jednej linii USB: 33,0 ps, failed; prawdziwa różnica 6 mm przy odgałęzieniu 6 mm na drugiej: passed", "", "",
  "Długie odgałęzienia na parach są rzadkie; fałszywy alarm zwraca przy tym uwagę na odgałęzienie, które samo jest wadą.",
  "Liczyć długość najkrótszej drogi między padami układu i złącza, a odgałęzienia zgłaszać osobno.")
W("Z34", "potwierdzony", "opis", "srednia", f"{R} {C} {S}",
  "różnica 1 mm (5,5 ps): failed. Tbit przy 225 MHz 444 ps: nadajnik 0,15 Tbit = 67 ps, odbiornik 0,4 Tbit = 178 ps; przy 340 MHz 44 i 118 ps, przy 594 MHz (HDMI 2.0) 25 i 67 ps",
  "TI HDMI Design Guide (kopia na e2e.ti.com, otwarta): odbiornik 0,4·Tbit przy 225 MHz, czyli najwyżej 178 ps; nadajnik 0,15·Tbit, czyli najwyżej 66 ps; EMCValidator.md podaje próg bez pochodzenia",
  "66 i 178 ps to granice złącza i odbiornika, a nie budżet samej płytki. Zalecenia układów (dopasowanie do około 5 mil) są dużo ostrzejsze, więc 5 ps jest rozsądnym celem, ale nie granicą błędu.",
  "Stan `failed` przy 1 mm różnicy na HDMI jest fałszywym alarmem względem specyfikacji.",
  "Dla HDMI: ostrzeżenie od 5 ps, `failed` dopiero od około 20–25 ps (ułamek 0,15 Tbit).")
W("Z35", "potwierdzony", "blad-implementacji", "niska", f"{R}",
  "ten sam język miedzi: 13,6 mm passed, po obrocie o 180° 14,6 mm ostrzeżenie (limit 14,29 mm)", "", "Druga wartość u mnie 14,6 mm, nie 15,0 mm (inne położenie siatki próbek).",
  "Błąd próbkowania siatką 2 mm sięga około 1,5 mm i liczy się tylko przy progu, który sam jest regułą kciuka.", "Dodać do próbek wierzchołki wypełnienia.")
W("Z36", "czesciowo", "blad-metody", "niska", f"{R} {C} {S}",
  "siatka 20 mm: najdalsza miedź 14,1 mm, passed; 21 mm: ostrzeżenie; 18 mm: ostrzeżenie przez brzeg płytki (17,5 mm). We wnętrzu dopuszczalny odstęp przelotek to √2·λ/20 = 20,2 mm, czyli λ/14",
  "JLCPCB: λ/20 w materiale płytki, d = odstęp środków przelotek, λ/10 dopuszczalne dla zwykłego łączenia mas",
  "Kod jest łagodniejszy od reguły „odstęp ≤ λ/20” najwyżej 1,41 raza i tylko we wnętrzu; przy krawędzi jest ostrzejszy.",
  "Różnica mieści się w rozrzucie reguł λ/10…λ/20, a brzeg płytki, najważniejszy dla promieniowania, jest oceniany surowiej.",
  "W dokumentacji napisać, że mierzona jest odległość miedzi od przelotki, a nie odstęp; ewentualnie domyślny `spacingFactor` 0,7.")
W("Z37", "potwierdzony", "opis", "niska", f"{R} {L}",
  "product.radio 2,4 GHz, siatka 10 mm: passed, uwaga „farthest ground copper is 7.1 mm from a ground via” bez częstotliwości; λ/20 przy 2,45 GHz = 2,9 mm", "dokumentacja: `frequencyMHz` 500 domyślnie", "",
  "Zszywanie całej płytki co 3 mm dla modułu radiowego nie jest zwykłym wymaganiem; liczy się okolica anteny i toru w.cz. Wynik powinien jednak podać, dla jakiej częstotliwości jest.",
  "Dopisać częstotliwość i λ/20 do uwagi; przy `product.radio` dodać zdanie, że pasmo radia nie było brane pod uwagę.")
W("Z38", "potwierdzony", "blad-metody", "niska", f"{R} {L}",
  "połówki GND i +3V3 obok siebie: 714,6/893,3/1143,9 MHz, tak samo jak pełne płaszczyzny", "", "",
  "Test zawsze ma stan `passed` i służy tylko jako informacja dla laboratorium.", "Liczyć z obrysu części wspólnej wypełnień i pominąć parę, która się nie pokrywa.")
W("Z39", "potwierdzony", "blad-metody", "niska", f"{R} {C}",
  "60×40 mm: 1191,0 MHz; obrócona o 30°: 993,0 MHz (błąd −17 %)", "", "", "Tylko informacja; płytki obrócone względem osi są rzadkie.", "Brać najmniejszy prostokąt opisany (po kątach krawędzi obrysu).")
W("Z40", "potwierdzony", "blad-metody", "srednia", f"{R} {S}",
  "S/GND/S/S/+3V3/S: failed „… are adjacent signal layers”; z dwiema masami: ostrzeżenie",
  "bez źródła publicznego; własna wiedza stackup-impedance.md: unikać, a gdy się nie da, prowadzić pod kątem prostym",
  "Stos jest gorszy od zalecanych (słabe odsprzęganie płaszczyzn, odniesienie do zasilania), więc uwaga jest słuszna; przesadny jest dopiero stan `failed`.",
  "Obie środkowe warstwy mają swoją płaszczyznę po drugiej stronie, tak samo jak w wariancie z dwiema masami, który dostaje tylko ostrzeżenie.",
  "Ostrzegać, gdy każda z dwóch warstw ma z drugiej strony pełną płaszczyznę masy lub zasilania; `failed` zostawić dla warstw bez sąsiedniej płaszczyzny.")
W("Z41", "potwierdzony", "udokumentowane-ograniczenie", "niska", f"{R} {L}",
  "wylewki 26 %: stackup i return-path passed, także dla przelotki daleko od wylewki; ground-plane ostrzega (26 % < 60 %)", "dokumentacja: `minPlaneFill` 0,25 „of the outline”", "",
  "Inny test ostrzega o tej samej płytce, a wylewka 25–60 % na warstwie wewnętrznej jest rzadsza niż pełna. Dla `return-path` liczy się miejsce przelotki, nie średnia.",
  "W `return-path` sprawdzać, czy płaszczyzna istnieje w miejscu przelotki.")
W("Z42", "potwierdzony", "opis", "niska", f"{R} {S}",
  "h 0,2 mm: 0,55 mm failed, 0,65 mm passed", "TI SPRACP4A 2.6: pary ≥ 90 mil (2,3 mm) od krawędzi płaszczyzny odniesienia",
  "Odstęp ponad centymetra to reguła kciuka dla dużej płytki; na płytce 50 mm szerokiej zakazałby połowy powierzchni.",
  "Program podaje próg w komunikacie, ale nie skąd pochodzi, a 0,6 mm jest wyraźnie łagodniejsze od obu otwartych źródeł.",
  "W dokumentacji nazwać regułę 3h i jej sens; rozważyć ostrzeżenie dla zegarów poniżej około 2,5 mm.")
W("Z43", "potwierdzony", "blad-implementacji", "niska", f"{R} {L}",
  "SYSCK: 25MHz: ostrzeżenie (80 mm > 57,2 mm); Y1: 25MHz: passed", "skills/pcbcraft-certification/settings.md:70: „a clock by the net or by the crystal”", "",
  "Instrukcja narzędzia zaleca sposób, który w tym teście nie działa. Skutek ograniczony, bo sieci XTAL/OSC są zegarami z nazwy.",
  "Dla wpisu będącego kwarcem lub generatorem objąć regułą sieci jego pinów sygnałowych albo poprawić opis.")
W("P08", "potwierdzony", "poprawne", "brak", f"{C} {R}", "14,29 mm i 57,2 mm (program podaje 57.2)", "", "", "c/(20·f·√4,4).", "")
W("P09", "potwierdzony", "poprawne", "brak", f"{C} {R}", "60 mm, εr 4,4: f10 = c/(2a√εr) = 1191 MHz, program 1191.0", "LearnEMC (wzór wnęki prostokątnej)", "", "Zgodny z podręcznikowym wzorem dla m,n = 1,0.", "")
