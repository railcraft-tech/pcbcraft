# Niezależny przegląd merytoryki EMC i RED

Stan kodu: `578ff04`. Data: 2026-12-31. Przegląd dotyczy poprawności technicznej (wzory, progi, jednostki, wnioski), a nie stylu kodu.

## Podsumowanie

**Rachunki są w większości poprawne, a słabym miejscem są warunki zaliczenia.** Wzory, jednostki, generatory zaburzeń, porównanie widma z limitem i stan prawny zgadzają się ze źródłami. Błędy siedzą w tym, co `EMCValidator` uznaje za wystarczające: kilka testów daje PASS tam, gdzie ochrony, kondensatora albo drogi powrotu prądu nie ma.

Ustaleń jest 19: 0 krytycznych, 4 wysokie, 6 średnich, 9 niskich. Wszystkie cztery wysokie to fałszywy PASS:

| Id | Co jest nie tak | Kluczowa liczba |
|---|---|---|
| F01 | Sam ferryt liczy się jako ochrona przed ESD | 18,5 A w układ przy 8 kV; HBM 2 kV to 1,33 A |
| F02 | Rezystor od 10 Ω ze 100 nF, a nawet bez kondensatora, liczy się jako ochrona | 9,7–11 A w układ przy 8 kV |
| F03 | Trzy testy liczą części oznaczone DNP | 27 części wyłączonych na prawdziwej płytce, wynik tych testów bez zmian |
| F04 | Na dwóch warstwach zegar nad przeciętą masą lub bez masy przechodzi bez uwagi | 60 mm zegara w poprzek przecięcia, wszystkie testy PASS |

Najbardziej opłacalna kolejność poprawek: F03 (jeden warunek w trzech plikach), F01 z F02 (jedna funkcja), F04, potem F05–F10.

## Metoda i zakres

1. Najpierw źródła (wykaz na końcu), potem kod, potem rachunki.
2. Zachowanie odtworzone na kopii repozytorium z HEAD, zbudowanej osobno. Zainstalowany `pcbcraft` powstał minutę przed commitem HEAD, więc nie był używany. Istniejące testy jednostkowe EMC na kopii: 121 zaliczonych, 0 niezaliczonych.
3. Generatory i ochrona portu policzone w ngspice własnymi netlistami, przesłuch własną metodą momentów 2-D.

| Plik | Co zawiera |
|---|---|
| `probe_emc.rs`, `.out` | 12 prób na małych płytkach, przez prawdziwy kod walidatora |
| `port_protection_cases.py`, `.out` | Prąd i ładunek w układzie przy ESD 8 kV dla różnych ochron |
| `generators.py`, `.out` | Kształt ESD, burst i udaru z netlist zgodnych z kodem |
| `crosstalk_2d.py`, `.out` | Sprzężenie dwóch ścieżek |
| `impedance_check.py`, `.out` | Impedancja z Elmera i opóźnienia wobec wzorów |
| `formulas.py`, `.out` | Rachunki jednostkowe |
| `mark_dnp.py`, `dnp_demo.out` | Płytka demonstracyjna KiCad z częściami DNP |
| `radio.out` | Uruchomienie `RadioIntegration` i `SpectrumLimits` |

Pewność: **U** – potwierdzone uruchomieniem, **R** – potwierdzone rachunkiem, **L** – z lektury kodu.

### Czego nie sprawdzono

- `config.rs` przejrzany tylko w części dotyczącej `product`; `product.rs` przeczytany w całości.
- Zakres pomocniczy: `domain/src/field/` i `application/src/field/` tylko pobieżnie (budowa i nazwy testów, dwa porównania impedancji z wzorem). `application/src/stackup/calculate.rs` i `ARCHITECTURE.md` nieczytane. Nie szukano tam błędów.
- Treść płatnych norm (wykaz na końcu). Tam, gdzie jej zabrakło, użyto starszych wydań dostępnych legalnie i jest to zaznaczone.
- Żaden wynik nie był porównany z pomiarem na prawdziwej płytce.

### Niezależność

- Nie otwierano niczego z `context/reviews/` ani `context/plans/`. Widoczne były: nazwa katalogu `2026-12-31-007-emc-red` w `git status`, tytuły pięciu ostatnich commitów i liczba plików.
- **Możliwe naruszenie:** materiały robocze do zadania zawierały sekcję z wcześniejszą krytyką walidatora. Pokrywa się ona tematem z F04, F05, F08, F11 i F14. Te punkty mają własne źródło i odtworzenie, ale nie są w pełni niezależnym odkryciem.

## Ustalenia

### F01. Sam ferryt liczy się jako ochrona przed ESD

**Wysoka, U + R.** `crates/application/src/validate/emc/port_protection.rs:286-287`

**Co robi kod.** Szukanie drogi od złącza do układu kończy się na każdej części, którą `is_filter` uznaje za filtr. Ferryt lub dławik w szereg daje więc PASS bez żadnego elementu do masy. Dokumentacja mówi to wprost: „a ferrite, or a choke on the way is enough”.

**Co mówi źródło.** TI SLAA530B, rozdz. 2.3.1 (wtórne, pełny tekst): „Small SMD passive components usually do not provide good protection against direct 8-kV IEC pulses but they can be used to protect against secondary pulses”. Do bezpośredniego wyładowania zaleca elementy ograniczające, takie jak TVS.

**Rachunek** (8 kV, układ jako diody do 3,3 V i masy z 1 Ω):

| Ochrona | Szczyt prądu | Ładunek |
|---|---|---|
| Żadna | 29,7 A | 1,16 µC |
| Ferryt 600 Ω, idealny, bez nasycenia | 18,5 A | 1,17 µC |
| Cewka 10 µH (kod słusznie ostrzega) | 16,1 A | 1,49 µC |
| TVS + 10 Ω | 4,1 A | 0,12 µC |
| Odniesienie: HBM 2 kV | 1,33 A | 0,20 µC |

Ferryt nie odprowadza ładunku, więc cały trafia do układu. Prawdziwy ferryt nasyca się i wypada gorzej niż w tym modelu.

**Próba obalenia.** TI wymienia ferryty jako jeden ze środków. Mówi o osłabieniu, nie o wystarczającej ochronie. Własna wiedza narzędzia też wymaga elementu ograniczającego na każdej dotykanej linii (`dist/.skills/pcbcraft/knowledge/emc-design.md:53-55` i `:99`).

**Skutek.** Czujnik na przewodzie z ferrytem 600R przed wejściem mikrokontrolera: wszystkie testy PASS (próba H1).

**Poprawka.** Ferryt i dławik traktować jak cewkę: przejście dalej i ostrzeżenie. PASS dopiero z elementem ograniczającym lub z dostateczną pojemnością do masy.

### F02. Rezystor od 10 Ω ze 100 nF, a nawet bez kondensatora, liczy się jako ochrona

**Wysoka, U + R.** `port_protection.rs:36`, `:40`, `:245-257`

**Co robi kod.** `is_held` zwraca `true`, gdy na drodze jest rezystor ≥ 10 Ω i ≥ 100 nF do masy. Kolejność R i C nie ma znaczenia. Gdy sieć za rezystorem ma nazwę zasilania albo wartość kondensatora jest nieczytelna, zwraca `true` bez żadnego kondensatora. Komentarz uzasadnia to tym, że ładunek podniesie 100 nF do 12 V, a resztę przejmie układ.

**Co mówi źródło.** TI SLAA530B, tabela 5-1 (wyładowanie pośrednie): z 39 Ω zatrzaśnięcie układu przy 3,0 kV, tak samo jak z 0 Ω. Dopiero 1 kΩ dało ponad 12 kV. Uwaga w rozdz. 2.3.1 mówi o przebiciu małych rezystorów i zaleca TVS dodatkowo.

**Rachunek.**

| Układ | Szczyt prądu | Ładunek w układzie |
|---|---|---|
| 10 Ω, za nim 100 nF, linia 0 V | 9,7 A | 0,93 µC |
| 10 Ω, za nim 100 nF, linia 3,3 V | 11,0 A | 1,10 µC |
| 100 nF przy złączu, za nim 10 Ω | 1,64 A, przez 2,6 µs | 1,01 µC |
| 100 nF przy złączu, za nim 1 kΩ | 0,02 A | 0,03 µC |

„Mała reszta” z komentarza to 80–94 % ładunku, który trafiłby do układu bez ochrony. Do napięcia, przy którym diody układu zaczynają przewodzić, 100 nF przyjmuje tylko 0,07–0,4 µC z 1,2 µC.

**Próba obalenia.** Przy złączu z kablem `io-filtering` i tak zgłosi brak filtra (H3), a brak kondensatora na szynie zgłosi `decoupling` (H4). Nie pomaga to przy przycisku lub porcie bez kabla ani wtedy, gdy TVS stoi na innym pinie tego złącza.

**Skutek.** Styk na przewodzie przez 10 Ω do pinu ze 100 nF: `port-protection` PASS. Przez 10 Ω do `+3V3` bez kondensatora na całej płytce: też PASS.

**Poprawka.** Liczyć prąd za rezystorem: `(U_C − U_IO) / R` z limitem prądu wyprowadzenia. Ze 100 nF daje to około 1 kΩ, zgodnie z własnym przepisem narzędzia dla przycisku (`emc-design.md:73`: element ograniczający, 1 kΩ, 100 nF). Wymagać kondensatora przed rezystorem, patrząc od złącza. Dla nazwanej szyny sprawdzić, czy ma kondensatory.

### F03. `decoupling`, `io-filtering` i `esd-path` liczą części niemontowane

**Wysoka, U.** `decoupling.rs:63-68`, `io_filtering.rs:49`, `esd_path.rs:65`

**Co robi kod.** Te trzy testy biorą części z płytki bez `is_fitted` (`model.rs:275`). Używają go tylko `port_protection.rs:268` i `converter_loop.rs`.

**Źródło.** Spójność wewnętrzna: dokumentacja `converter-loop` mówi, że niemontowane kondensatory się nie liczą, a kod zna atrybut z footprintu (`mod.rs:361`). Fizyki nie trzeba tu dowodzić, bo części nie ma na płytce.

**Odtworzenie.**

- A2: jedyny kondensator 100 nF przy układzie oznaczony DNP – `decoupling` PASS.
- B2/B3: jedyny TVS przy USB oznaczony DNP – `io-filtering` i `esd-path` PASS. `port-protection` zgłasza błąd tylko wtedy, gdy podano `product.ports`.
- Płytka demonstracyjna KiCad z 27 częściami `C*` i `D*` oznaczonymi DNP: wynik tych trzech testów identyczny. Zmianę zauważył tylko `converter-loop`.

**Skutek.** Wariant produktu bez ochrony lub odsprzęgania dostaje zielony wynik.

**Poprawka.** Filtrować przez `is_fitted` w jednym miejscu, przy budowie listy części, i pisać w wyniku, które części pominięto.

### F04. Na dwóch warstwach brak drogi powrotu prądu przechodzi bez uwagi

**Wysoka, U.** `clock_routing.rs:132`, `ground_plane.rs:29` i `:114`

**Co robi kod.** `clock-routing` sprawdza płaszczyznę pod zegarem tylko przy więcej niż dwóch warstwach. `ground-plane` zgłasza dopiero więcej niż trzy osobne kawałki masy, a przy dwóch lub trzech nie pisze nic.

**Co mówi źródło.** Dokumentacja `EMCValidator` mówi: „Without the plane it goes around, and that loop radiates”.

**Odtworzenie.**

- G1: masa przecięta na dwie niepołączone połowy z przerwą 2 mm, zegar 60 mm w poprzek – wszystkie testy PASS.
- G2: 80 mm zegara, pod którym w ogóle nie ma masy (wylewka na 62 % płytki) – `ground-plane`, `clock-routing`, `return-path` PASS. Ostrzega tylko `board-edge`, z innego powodu.
- L: trzy osobne kawałki GND, niczym niepołączone – `ground-plane` PASS.

**Próba obalenia.** Dokumentacja zastrzega „when an inner layer exists”, a skill odsyła do skryptu `plane-gaps`. Wynik testu nic o tym nie mówi. Użytkownik dwuwarstwowej płytki widzi zielony `clock-routing`.

**Poprawka.** Sprawdzać ciągłość masy pod zegarem także na dwóch warstwach. Ostrzegać od dwóch niepołączonych kawałków. Do tego czasu dopisywać do wyniku: „na dwóch warstwach nie sprawdzono masy pod zegarem, uruchom `plane-gaps`”.

### F05. Przejście między odniesieniem GND i zasilaniem przechodzi bez kondensatora

**Średnia, U + R.** `crates/application/src/geometry/returns.rs:56-82`, `return_path.rs`

**Co robi kod.** `Planes::of` traktuje wylewki masy i zasilania jednakowo. Gdy odniesienie się zmienia, wystarcza przelotka masy w promieniu.

**Co mówi źródło.** Własna wiedza narzędzia (`dist/.skills/pcbcraft/knowledge/routing.md:29`): przy przejściu z masy na zasilanie potrzebny jest kondensator 100 nF obok przelotki, a przelotka masy tego nie zrobi.

**Rachunek.** Płytka 50 × 80 mm, rdzeń 1,065 mm: pojemność płaszczyzn 146 pF, czyli 10,9 Ω przy 100 MHz. Kondensator 100 nF z 1 nH ma 0,61 Ω. Przelotka masy łączy się tylko z jedną z tych płaszczyzn.

**Odtworzenie.** S/GND/+3V3/S, zegar z góry na dół: bez przelotki masy FAIL (F1), z przelotką 0,6 mm obok i bez kondensatora na całej płytce PASS (F2).

**Próba obalenia.** Kondensatory odsprzęgające bywają w pobliżu i zmniejszają skutek, a skrypt `plane-gaps` zgłasza zmianę odniesienia na inną sieć. Stąd waga średnia. Rada „here one more ground via fits” jest jednak w tym układzie niewłaściwa.

**Poprawka.** Rozróżnić zmianę GND–GND (przelotka) od GND–zasilanie (kondensator między tymi sieciami w promieniu, np. 5 mm, i jego przelotki).

### F06. Limit przesłuchu na dwóch warstwach jest za łagodny

**Średnia, U + R.** `crosstalk.rs:82-90`

**Co robi kod.** Na dwóch warstwach limitem jest mniejsza z wartości 3H i 2W. Przy ścieżce 0,2 mm i dielektryku 1,5 mm wychodzi 0,40 mm zamiast 4,5 mm.

**Co mówi źródło.** Reguła 3W (2W między krawędziami) jest przytoczona poprawnie. Altium (wtórne, artykuł): przy grubszym dielektryku 3W nie wystarcza.

**Rachunek** (metoda momentów, sprawdzona z Hammerstadem-Jensenem: 71,0, 143,4 i 48,7 Ω, zgodność do 0,1 Ω):

| Płytka | Odstęp | Werdykt kodu | Przesłuch zbliżny |
|---|---|---|---|
| 2 warstwy, W 0,2, H 1,5 | 0,41 mm | PASS | **18,7 %** |
| 2 warstwy, W 0,15, H 1,5 | 0,31 mm | PASS | **20,7 %** |
| 2 warstwy, W 0,2, H 0,7 | 0,41 mm | PASS | 12,4 % |
| 4 warstwy, W 0,2, H 0,2 | 0,61 mm | PASS | 1,7 % |
| 4 warstwy, W 0,2, H 0,2 | 0,41 mm | ostrzeżenie lub FAIL | 3,1 % |

Kod przepuszcza na dwóch warstwach jedenastokrotnie większe sprzężenie niż na czterech.

**Skutek.** `SPI_CLK` obok `ADC_IN` przez 90 mm z odstępem 0,41 mm: PASS (D1), przy około 0,6 V zakłócenia z zegara 3,3 V. Ta liczba dotyczy linii dłuższej niż pół czasu narastania.

**Poprawka.** Dla pary zegar i wejście analogowe liczyć współczynnik sprzężenia z W, H i odstępu i oceniać jego wartość. Prościej: stosować 3H, a gdy to niewykonalne, ostrzegać i zalecić masę między ścieżkami.

### F07. `crosstalk` pomija krótkie odcinki i warstwy wewnętrzne

**Średnia, U.** `crosstalk.rs:94` i `:137`

**Co robi kod.** Każdy odcinek krótszy niż 5 mm odpada przed porównaniem, a odcinki tej samej pary nie są sumowane. Warstwy wewnętrzne nie są sprawdzane.

**Źródło.** Dokumentacja testu obiecuje ścieżki, których odstęp jest za mały „for at least `minParallelMm`”.

**Odtworzenie.** Odstęp 0,10 mm na 90 mm: w jednym kawałku FAIL (D2), te same 90 mm w odcinkach po 4,5 mm PASS (D3), na In2.Cu PASS (D5).

**Skutek.** Ścieżka prowadzona przez autorouter lub z łukami jest dzielona na krótkie odcinki i znika z testu.

**Poprawka.** Sumować wspólną długość dla pary sieci i warstwy, dopiero potem porównać z `minParallelMm`. Dodać warstwy wewnętrzne. Ograniczenie do zewnętrznych jest udokumentowane, ale wynik powinien o nim mówić.

### F08. `stackup` odrzuca popularny układ sześciu warstw i przepuszcza płaszczyznę z 25 % miedzi

**Średnia, U.** `stackup.rs:14`, `:25`, `:46-68`

**Fałszywy FAIL.** S/GND/S/S/+3V3/S dostaje FAIL „In2.Cu and In3.Cu are adjacent signal layers” (E1). Ten sam układ z dwiema masami tylko ostrzega (E2). Każda warstwa sygnałowa ma tu sąsiednią płaszczyznę. Układ jest słabszy dla EMC, ale to materiał na ostrzeżenie.

**Fałszywy PASS.** Wylewka +3V3 na 26 % płytki liczy się jako płaszczyzna i `stackup` przechodzi (E3). Ten sam plik dla ostrzeżenia wymaga od masy 60 %. Częściowo ratuje to `clock-routing`, który w tej próbie ostrzegł.

**Poprawka.** Dla pary sygnałowej między dowolnymi pełnymi płaszczyznami dawać ostrzeżenie. Podnieść próg płaszczyzny do 60 % albo liczyć pokrycie pod ścieżkami.

### F09. Informacja, od jakiej długości kabla wymagany jest udar, jest błędna

**Średnia, L.** `port_protection.rs:46-49` i `:135-145`, `docs/user-guide/tests/EMCValidator.md` (akapit o `port-protection`), `docs/user-guide/product.md:28`

**Co robi kod.** Dla każdego portu: burst powyżej 3 m, udar powyżej 30 m, z powołaniem na IEC 61000-6-1 i 6-2.

**Co mówi źródło.** IS 14700-6-1:2008 i IS 14700-6-2:2008, czyli IEC 61000-6-1:2005 i 6-2:2005 (pierwotne, pełny tekst, tabele 2–4):

| Port | IEC 61000-6-1 (dom) | IEC 61000-6-2 (przemysł) |
|---|---|---|
| Sygnałowy | burst powyżej 3 m, **udaru nie ma** | burst powyżej 3 m, udar powyżej 30 m |
| Zasilanie DC | burst powyżej 3 m, **udar ±0,5 kV bez warunku długości** | tak samo, burst ±2 kV |
| Zasilanie AC | burst i udar bez warunku długości | tak samo |

Wyjątki dla DC: bateria odłączana do ładowania i zasilacz AC/DC (bada się jego stronę AC). Port DC, który nie jest przeznaczony do sieci rozdzielczej DC, traktuje się jak sygnałowy.

**Skutek.** Sterownik 24 V zasilany z sieci rozdzielczej DC kablem 5 m: komunikat wymienia tylko burst, a norma wymaga też udaru. Przy kablu 2 m nie ma żadnego komunikatu. Odwrotnie, czujnik domowy z kablem 35 m dostaje informację o udarze, którego 6-1 na porcie sygnałowym nie przewiduje.

**Zastrzeżenie.** Tabel z wydań 2016 nie udało się otworzyć. EN 61000-6-1:2007 i EN 61000-6-2:2005, oparte na sprawdzonych wydaniach, są nadal cytowane pod dyrektywą EMC.

**Poprawka.** Rozróżnić rodzaj portu (sygnał, DC, AC) w `product.ports` albo po sieci zasilania i podać warunki z tabel.

### F10. Moc promieniowana nie uwzględnia kilku torów nadawczych ani formowania wiązki

**Średnia, U + R.** `crates/domain/src/radio.rs:14-16`, `radio_integration/power.rs:98` i `:114`

**Co robi kod.** EIRP = moc + zysk − straty, dla jednego wpisu. Uwaga w wyniku wymienia rzeczy niesprawdzone, ale nie tę.

**Co mówi źródło.** ETSI EN 300 328 V2.2.2 (pierwotne, pełny tekst), 5.4.2.2.1.2: moce wszystkich torów sumuje się, a `Pout = A + G + Y`, gdzie Y to dodatkowy zysk z formowania wiązki.

**Rachunek.** Moduł 2×2, 17 dBm na tor, antena 2 dBi, limit 20 dBm. Kod: „19 dBm, 1 dB below 20 dBm”, PASS. Według normy 22,0 dBm, a z Y = 3 dB 25,0 dBm.

**Próba obalenia.** Kto wpisze moc sumaryczną, dostanie dobry wynik dla przypadku bez formowania wiązki. `product.md` prosi jednak o moc „at the output of the transmitter”, a karty modułów często podają ją na tor.

**Poprawka.** Pola `chains` (domyślnie 1) i `beamforming` w `product.radio` oraz zdanie o tym w uwadze i dokumentacji.

### F11. `via-stitching` używa λ/20 jako promienia i nie zna pasma radia

**Niska, U.** `via_stitching.rs:32`, `:58`

Limit λ/20 (14,3 mm przy 500 MHz) dotyczy odległości najdalszej miedzi od przelotki, a nie rozstawu. Siatka o rozstawie 20 mm przechodzi, bo jej środek leży 14,1 mm od przelotek (próba J). Kod dopuszcza więc rozstaw 1,4 raza większy niż λ/20.

Domyślne 500 MHz nie zmienia się, gdy `product.radio` podaje 2,4 GHz, choć tam λ/20 to 2,9 mm. Skill o antenach każe ustawić to ręcznie.

**Poprawka.** Promień λ/(20·√2) albo opis limitu jako promienia. Przy podanym radiu co najmniej uwaga w wyniku.

### F12. `decoupling` zalicza kondensator dowolnej wartości

**Niska, U + R.** `decoupling.rs:63-68`

Liczy się najbliższy kondensator, jaki by nie był. Z 22 pF zamiast 100 nF test przechodzi (A3). Przy 10 MHz to 723 Ω wobec 0,16 Ω, a ładunek 1 nC zmienia napięcie na 22 pF o 45 V, na 100 nF o 10 mV. Kod czyta wartości, ale używa ich tylko do wykrycia braku małego kondensatora na szynie.

**Źródło.** Rachunek z C = Q/U.

**Poprawka.** Pomijać kondensatory o znanej wartości poniżej 10 nF. `converter-loop` ma już taki próg.

### F13. `switching-copper` nie zna nazw PHASE i VSW

**Niska, U.** `switching_copper.rs:27`

Węzeł 400 mm² o nazwie `SW` lub `BUCK_SW` daje FAIL, a `PHASE` i `VSW` dają PASS (próba I). Lista wyprowadzeń w tym samym projekcie zna obie nazwy (`crates/domain/src/net/pins.rs:39`). Pominięcie `SW1` jest udokumentowane i ma powód (przyciski).

**Poprawka.** Brać węzeł z wykrytej przetwornicy, a nazwę tylko jako uzupełnienie.

### F14. `board-edge` dopuszcza zegar 0,6 mm od krawędzi

**Niska, L + źródło.** `board_edge.rs:36`

Limit 3H daje na czterech warstwach (H 0,2) 0,6 mm. To reguła praktyczna. PASS nie znaczy więc, że wpływ krawędzi jest pomijalny, a dokumentacja nie podaje, skąd wzięto 3H.

**Poprawka.** Ostrzeżenie dla zegarów bliżej niż kilka milimetrów, z podaniem odległości, albo opis pochodzenia progu.

### F15. `port-protection` bez `product.ports` pokazuje zielony znak

**Niska, U.** `port_protection.rs:119-133`

Gdy nie podano portów, nic nie jest oceniane, a wynik to PASS z uwagą (H5). Dokumentacja to mówi, ale w podsumowaniu widać tylko ✓. Osobny stan „pominięty” istnieje i używa go `harmonic-limits`.

**Poprawka.** Zwracać `Skipped`.

### F16. Kwarc w `product.frequencies` nie włącza reguł zegara

**Niska, U.** `clock_routing.rs:126`, `dist/.skills/pcbcraft-certification/settings.md:70`

Skill pozwala podać zegar „by the net or by the crystal”. `SYSCK: …` daje ostrzeżenie o 90 mm (K1), a `Y1: …` PASS (K2), bo kod szuka tylko nazwy sieci. Dla `FrequencyResponse` i `SpectrumLimits` klucz kwarcu działa.

**Poprawka.** Przenieść częstotliwość z części `Y*` na jej sieci albo poprawić opis.

### F17. Limit 5 ps dla HDMI jako FAIL nie wynika ze specyfikacji

**Niska, R.** `diff_pair_skew.rs:90`

TI, HDMI Design Guide (wtórne, pełny tekst): przy zegarze 225 MHz nadajnik może mieć 66 ps, odbiornik 178 ps przesunięcia w parze. Kod daje FAIL powyżej 5 ps, czyli 0,9 mm. Ciasny próg ma sens dla sygnału współbieżnego, ale wtedy jest ostrożnością EMC i powinien ostrzegać. Dokumentacja nie podaje jego pochodzenia.

**Poprawka.** Ostrzeżenie od 5 ps, FAIL przy wartości ze specyfikacji, oba ze źródłem.

### F18. Opis udaru 8/20 µs dotyczy tylko 2 Ω

**Niska, R.** `docs/user-guide/tests/PortImmunity.md:50`

Dokumentacja podaje 8/20 µs w zwarciu dla 2, 12 i 42 Ω. Model daje:

| Źródło | Prąd zwarcia przy 1 kV | Czoło i półszczyt |
|---|---|---|
| 2 Ω | 483 A | 7,0 / 16,7 µs |
| 12 Ω | 83 A | 2,7 / 22 µs |
| 42 Ω | 21,9 A | 1,5 / 12,3 µs |

Model jest prawidłowy: dodatkowe 10 Ω z 9 µF oraz 40 Ω z 0,5 µF (Teseq, tablica; ST AN4275) zmieniają kształt prądu. Błędny jest tylko opis.

**Poprawka.** Dopisać, że 8/20 µs dotyczy 2 Ω.

### F19. Nieaktualne wydania norm podstawowych

**Niska, źródło.** `dist/.skills/pcbcraft-certification/tests.md:33`, dokumentacja zapadów DC

- IEC 61000-4-2:2008 ma następcę: wydanie 3.0 z marca 2025 (pierwotne, podgląd). Przypadki dla złączy są w nim w tabeli E.1.
- IEC 61000-4-29:2000 ma następcę: wydanie 2.0 z 30 lipca 2026 (wtórne, wynik wyszukiwania). Zakresu zmian nie udało się przeczytać.

Normy zharmonizowane odwołują się nadal do starszych wydań (EN 301 489-1 V2.2.3 do EN 61000-4-2:2009), więc dzisiejsze badania nie są przez to błędne. Wystarczy dopisek o nowych wydaniach.

## Sprawdzone i poprawne

| Liczba lub wzór | Miejsce | Źródło lub rachunek | Werdykt |
|---|---|---|---|
| λ/20 przy 500 MHz, εr 4,4 = 14,3 mm | `via_stitching.rs:58` | rachunek | poprawne |
| Zegar poniżej λ/20 piątej harmonicznej: 57 mm dla 25 MHz | `clock_routing.rs`, `product.md` | 57,2 mm | poprawne |
| Rezonans płaszczyzn, 100 mm: 714,6 MHz | `cavity.rs` | c/(2a√εr) | poprawne |
| 7 ps/mm wewnątrz | `diff_pair_skew.rs` | 7,00 przy εr 4,4 | poprawne |
| 5,5 ps/mm na zewnątrz | `diff_pair_skew.rs` | 5,7–6,0 z metody momentów | przybliżone, zaniża skos o 4–9 % |
| 0,7 nH/mm | `esd_path.rs` | 0,74 przy H 1,5; 0,35–0,42 przy H 0,1–0,2 | poprawne dla 2 warstw, ostrożne dla 4 |
| 1 nH dodaje 30–40 V przy 8 kV | `EMCValidator.md` | około 30 V z 30 A i 0,8 ns; model: 18,5 A/ns przy 4 kV | poprawne |
| 8 kV × 150 pF = 1,2 µC; 1,2 V na 1 µF | `port_protection.rs:42` | rachunek | poprawne |
| USB 480 Mb/s: linia krótka do 15 mm | `EMCValidator.md` | 500 ps / 6 / 5,5 = 15,2 mm | poprawne |
| Impedancja 90 Ω i 100 Ω, obliczenie Elmerem | `pair_impedance.rs` | linia 43,7 Ω wobec 44,1 Ω ze wzoru; para 91,0 wobec 94,9 Ω bez soldermaski | poprawne |
| ESD: 3,75 A/kV, 0,8 ns, 2 A/kV w 30 ns, 1 A/kV w 60 ns | `disturbance.rs` | ngspice przy 4 kV: 14,8 A; 0,82 ns; 7,98 A; 4,02 A; tolerancja 30 % | poprawne |
| Burst 5/50 ns, 50 Ω, 75 impulsów | `disturbance.rs`, `disturb.rs` | IS 14700-4-4; ngspice 5,1/49,4 ns, 501 V na 50 Ω | poprawne |
| Udar 1,2/50 µs, sprzęganie 18 µF, 10 Ω + 9 µF, 40 Ω + 0,5 µF | `disturbance.rs` | ST AN4275, tablica Teseq; ngspice 1,48/50,1 µs | poprawne |
| Poziomy odporności dla domu | `testing.md` | IS 14700-6-1, tabele 1–4 | poprawne |
| dBm na dBµV: 107 przy 50 Ω | `domain/src/spectrum/` | 106,99 | poprawne |
| Granice korekty pasma 0…20·log(B2/B1) i porządek detektorów | `domain/src/spectrum/` | rachunek; uruchomienie: szczyt nad limitem średniej „decides nothing” | poprawne, ostrożne |
| Limity klasy B i FCC 15.107, 15.35 | dokumentacja | 47 CFR; CISPR tylko z omówień | poprawne |
| EIRP jednego toru, 20 dBm przy 2,4 GHz | `radio.rs:14`, dokumentacja | EN 300 328, 4.3.2.2.3 | poprawne |
| Gęstość mocy: 100 mW w 20 cm = 0,2 W/m² | `radio.rs` | P/(4πr²) = 0,199 | poprawne |
| Limity 1999/519/WE: 10 W/m², 61 V/m od 2 GHz | dokumentacja | załącznik III, tabela 2 | poprawne |
| Granica λ/2π, 2 cm przy 2,4 GHz | `radio.rs` | 19,9 mm | poprawne |
| EN 300 328 V2.2.2, EN 301 893 V2.2.1 (V2.1.1 do 15.05.2028), EN 303 687, EN 18031 | `compliance-eu.md:54-63` | decyzja 2022/2191 ze zmianami, w tym 2026/2003 i 2026/2770 | aktualne |
| EN 62311 i 62479 niecytowane pod RED | `compliance-eu.md:62` | ta sama decyzja | poprawne |
| EN 55032, 55035 i 55014-1 pod dyrektywą EMC | `compliance-eu.md:58` | decyzja 2019/1326, wersja 2022-06-10 | poprawne |

Dobrze zrobione jest też zastrzeganie granic: `PortImmunity`, `SpectrumLimits` i `harmonic-limits` mówią w wyniku, czego nie dowodzą.

## Braki wobec deklaracji

- **Emisja promieniowana.** Narzędzie zna częstotliwości i długości kabli, ale nie szacuje, czy kabel przekroczy limit. 5 µA prądu współbieżnego w metrowym kablu daje przy 100 MHz około 36 dBµV/m w odległości 10 m, a limit klasy B to 30 dBµV/m.
- **Zaburzenia radiowe w kablach** (IEC 61000-4-6), wymagane przez IEC 61000-6-1 powyżej 3 m, nie mają testu ani uwagi przy `cable`.
- **Zaburzenia współbieżne.** `PortImmunity` podaje burst na linię względem masy płytki. Sprzężenie przez klamrę na cały kabel jest pominięte.
- **Nadawanie jednoczesne.** `RadioIntegration` mówi, że wpisy się sumują, ale nie sumuje ich w ekspozycji.
- **Port zasilania.** `product.ports` nie odróżnia sygnału, DC i AC, od czego zależą wymagane badania (F09).

## Nieudowodnione podejrzenia

Nie znaleziono źródła, które by je potwierdzało lub obalało.

- Progi `decoupling` 5 i 8 mm, `io-filtering` 25 mm, `inductor-leakage` 15 i 8 mm, `minFill` 0,6 oraz promień `return-path` 1 mm lub 2H nie mają podanego pochodzenia. 25 mm wydaje się dużo wobec 10 mm z własnej wiedzy narzędzia.
- Domyślne 100 pF dla burst to dolny koniec zakresu 100–1000 pF klamry. Łagodniejszy wybór jest udokumentowany.
- `esd-path` ostrzega na każdej płytce 1,6 mm z jedną przelotką, bo 1,6 > 1,5 mm. Fizycznie da się to obronić, ale ostrzeżenie, które pojawia się zawsze, przestaje być czytane.
- Wysokość dielektryka to odległość do następnej warstwy, także gdy nie jest ona płaszczyzną. Wtedy 3H w `crosstalk` i `board-edge` może być za małe.
- Zapad DC jest modelowany jako zwarcie przez 0,1 Ω. Wydanie 2.0 IEC 61000-4-29 mogło zmienić wymagania dla stanu niskiej impedancji, czego nie udało się sprawdzić.

## Źródła

### Pierwotne

| Dokument | Co widziano |
|---|---|
| [ETSI EN 300 328 V2.2.2](https://www.etsi.org/deliver/etsi_en/300300_300399/300328/02.02.02_60/en_300328v020202p.pdf) | Pełny tekst |
| [ETSI EN 301 489-1 V2.2.3](https://www.etsi.org/deliver/etsi_en/301400_301499/30148901/02.02.03_60/en_30148901v020203p.pdf) | Pełny tekst, rozdz. 9 |
| [IS 14700-6-1:2008 = IEC 61000-6-1:2005](https://law.resource.org/pub/in/bis/S04/is.14700.6.1.2008.pdf) | Pełny tekst, tabele 1–4 |
| [IS 14700-6-2:2008 = IEC 61000-6-2:2005](https://law.resource.org/pub/in/bis/S04/is.14700.6.2.2008.pdf) | Pełny tekst, tabele 2–4 |
| [IS 14700-4-4:2008 = IEC 61000-4-4:2004](https://law.resource.org/pub/in/bis/S04/is.14700.4.4.2008.pdf), [IS 14700-4-2:2008](https://law.resource.org/pub/in/bis/S04/is.14700.4.2.2008.pdf) | Pełny tekst, starsze wydania |
| [IEC 61000-6-1:2016](https://cdn.standards.iteh.ai/samples/21311/b65cb3d79e31457fbda2d52c3d8ddb6f/IEC-61000-6-1-2016.pdf), [IEC 61000-4-2:2025](https://cdn.standards.iteh.ai/samples/105395/ca2dc8fb88544348be0e0c563ab3ed2a/IEC-61000-4-2-2025.pdf) | Podgląd: definicje, spis treści |
| Decyzja 2022/2191 (CELEX `02022D2191-20251211`), [2025/893](https://www.boe.es/doue/2025/138/L00001-00004.pdf), [2026/2003](https://www.boe.es/doue/2026/2003/L00001-00005.pdf), [2026/2770](https://www.boe.es/doue/2026/2770/L00001-00003.pdf) | Pełny tekst |
| Decyzja 2019/1326 (CELEX `02019D1326-20220610`), Dz.U. C 246 z 13.7.2018, zalecenie 1999/519/WE | Pełny tekst z publications.europa.eu |
| Dyrektywa 2014/53/UE, [art. 3](https://www.legislation.gov.uk/eudr/2014/53/article/3) i art. 17 | Pełny tekst |
| 47 CFR 15.35 i 15.107 | Pełny tekst (Cornell LII) |

### Wtórne

| Dokument | Co widziano |
|---|---|
| [TI SLAA530B, System-Level ESD](https://www.ti.com/lit/pdf/slaa530) | Pełny tekst |
| [TI HDMI Design Guide](https://e2e.ti.com/cfs-file/__key/communityserver-discussions-components-files/138/4812.Texas-Instruments-HDMI-Design-Guide.pdf) | Pełny tekst |
| [ST AN4275, udar](https://e2e.ti.com/cfs-file/__key/communityserver-discussions-components-files/73/IEC_2D00_61000_2D00_4_2D00_5.pdf), [tablica Teseq](https://e2e.ti.com/cfs-file/__key/communityserver-discussions-components-files/14/7875.4_5F00_Transient_5F00_immunity_5F00_testing.pdf) | Pełny tekst |
| [NIST IR 5015, linie sprzężone](https://nvlpubs.nist.gov/nistpubs/Legacy/IR/nistir5015.pdf) | Pobieżnie |
| [Altium o przesłuchu](https://resources.altium.com/p/crosstalk-elimination-techniques-in-altium-designer) | Omówienie strony przez narzędzie do czytania |
| [IEC 61000-4-29:2026, wpis katalogowy](https://genorma.com/en/standards/iec-61000-4-29-2026-ed2) | Tylko wynik wyszukiwania |

### Niedostępne

- IEC 61000-6-1 i 61000-6-2:2016, tabele portów.
- IEC 61000-4-29 (oba wydania), IEC 61000-4-5, IEC 61000-4-2 od wydania 2: treść wymagań.
- CISPR 16 i CISPR 32, EN 62311, EN 62479.
- Nota Intela AN 958 o przesłuchu: tylko wycinek z wyszukiwarki, więc nie jest podstawą żadnego ustalenia.
