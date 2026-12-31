# Przegląd obliczeń EMC i RED w pcbcraft

31 grudnia 2026 · badana wersja `578ff0436b24dd7952925b7b37f6dfa74e7807f9` · [skrypt odtwarzający](repro.py) · [wyniki z CLI](wyniki.txt)

**Największe ryzyko to pominięcie problemu przy wyniku `passed`.** Ten sam poziom na granicy pasm dostaje dwa różne limity. Rezonans dokładnie na sprawdzanej harmonicznej znika między punktami symulacji. Element wyłączony z montażu potrafi zaliczyć kontrolę odsprzęgania. Część ograniczeń autorzy opisali wprost, m.in. dla impedancji i ekspozycji. Poniżej oddzielam takie ograniczenia od błędów implementacji.

| Kolejność prac | Co warto zabezpieczyć testem regresyjnym | Dowód i źródła |
|---|---|---|
| 1 | Zmiana zakresu, rezerwy lub gęstości siatki nie może ukryć przekroczenia | [S1–S5](#widmo), [C1](#obwody) |
| 2 | Status montażu, zwarcie równoległe do filtru, łączność masy i ciągłość ścieżek muszą wpływać na ocenę zgodnie z fizycznym układem | [L1–L6](#pcb) |
| 3 | Wynik kontroli anteny ma uwzględniać obszary na właściwych warstwach. Ocena ekspozycji wymaga jawnego scenariusza transmisji | [R1–R4](#radio) |
| 4 | Oddzielić parametry generatora i portu, zakres symulacji oraz kryteria elementu. Pokazać odcinki pominięte w ocenie integralności sygnałów | [C2–C6](#obwody), [L7–L10](#pcb) |

**24 uwagi i kontrola modelu ESD.** Przypisałem 14 uwagom P1, dziewięciu P2 i jednej P3. P1 oznacza możliwość błędnej decyzji w konkretnym przypadku lub ryzyko wykorzystania wyniku poza zakresem modelu w ocenie ekspozycji. P2 obejmuje zawężone modele, fałszywe alarmy i zalecenia metodyczne. P3 dotyczy informacji pomocniczych. To kolejność proponowana na potrzeby przeglądu kodu. Każdy punkt podaje rodzaj zastrzeżenia, warunki jego wystąpienia, podstawę i sposób sprawdzenia poprawki. Oznaczenia prób odpowiadają pierwszej kolumnie [wyników](wyniki.txt). Status dotyczy wskazanego podtestu.

## Zakres oceny i dokumenty odniesienia

- Dla urządzenia radiowego objętego RED rozdzielam ochronę zdrowia i bezpieczeństwo z art. 3 ust. 1 lit. a, kompatybilność elektromagnetyczną z lit. b oraz efektywne wykorzystanie widma z ust. 2. Integracja modułu, dobór anteny i konfiguracja urządzenia końcowego mają znaczenie dla oceny producenta. Podstawą są [dyrektywa 2014/53/UE, art. 3, 10, 16 i 17](https://eur-lex.europa.eu/eli/dir/2014/53/oj/?locale=pl) i zasady stosowania odniesień z art. 50. Dla sprzętu podlegającego dyrektywie EMC analizuje się emisję i odporność w reprezentatywnych konfiguracjach. Zob. [dyrektywa 2014/30/UE, art. 2 oraz załączniki I i II](https://eur-lex.europa.eu/legal-content/PL/TXT/?uri=CELEX%3A32014L0030).
- Sprawdzam konkretne metody i wydania. Przykładowo [ETSI EN 301 489-1 V2.2.3, rozdz. 5–9 i tabele 1–2](https://www.etsi.org/deliver/etsi_en/301400_301499/30148901/02.02.03_60/en_30148901v020203p.pdf#page=19) wiąże badania z portami, trybami pracy i kryteriami działania. Trzeba dobrać odpowiednią część szczegółową. [ETSI EN 300 328 V2.2.2, rozdz. 1 i 4.3](https://www.etsi.org/deliver/etsi_en/300300_300399/300328/02.02.02_60/en_300328v020202p.pdf#page=16) służy tu do sprawdzenia przykładu szerokopasmowej transmisji 2,4 GHz. Dla konkretnego wyrobu pozostaje dobór właściwych norm oraz sprawdzenie zakresu ich przywołania w Dzienniku Urzędowym UE.
- Przejrzałem `EMCValidator`, `SpectrumLimits`, `FrequencyResponse`, `PortImmunity` i `RadioIntegration`, powiązane obliczenia oraz wskazane niżej fragmenty dokumentacji i procedury przeglądu CE. Weryfikuję wnioski, które program wyciąga z danych. Poza zakresem pozostają pełna walidacja solverów, badania produktu w laboratorium, wszystkie możliwe profile urządzeń i pozostałe wymagania RED. Właściwe rozróżnienie między wynikiem podtestu a oceną produktu jest już opisane w [instrukcji interpretacji wyników](../../../dist/.skills/pcbcraft-certification/results.md#L115-L120).
- Wartości graniczne w próbach są dobrane do wykazania działania algorytmu, chyba że podaję ich konkretne pochodzenie. Noty producentów uzasadniają mechanizmy fizyczne lub zalecenia dla określonych układów. Progi heurystyk pcbcraft, np. 5 mm, 3h i 100 mm², traktuję jako reguły projektowe. Nie przypisuję tym wartościom rangi wymagania dyrektywy.

<a id="widmo"></a>
## Widmo i porównania z limitami

### S1 · P1 · Przycięcie pasma zmienia limit wspólnego punktu

[Dane próby](repro.py#L67-L70) · [Wynik](wyniki.txt#L1-L2)

**Błąd implementacji.** [spectrum_limits.rs, 457–468](../../../crates/application/src/validate/spectrum_limits.rs#L457-L468) przycina linię ograniczeń przed oceną. [limit_line.rs, 134–163](../../../crates/domain/src/spectrum/limit_line.rs#L134-L163) usuwa pasmo, z którego pozostał sam punkt. Jednocześnie `at` oraz [comparison.rs, 162–180](../../../crates/domain/src/spectrum/comparison.rs#L162-L180) wybierają niższy limit ze wszystkich pasm obejmujących punkt. Po przycięciu jeden z kandydatów już nie istnieje.

**Próba S1a/b.** Detektor quasi-peak, RBW 9 kHz, próbki co 4 kHz. W obu wywołaniach ta sama próbka 58 dBµV przy 5 MHz pozostaje w zakresie. Sąsiednie limity wynoszą 56 i 60 dBµV.

| Zakres oceny | Limit przy 5 MHz | Zapas | Status |
|---|---:|---:|---|
| 4,996–5,004 MHz | 56 dBµV | −2 dB | `failed` |
| 5,000–5,004 MHz | 60 dBµV | +2 dB | `passed` |

**Podstawa i poprawka.** [47 CFR § 15.107(a)](https://www.law.cornell.edu/cfr/text/47/15.107) wprost określa niższy limit na granicy. To amerykański przykład użyty w [SpectrumLimits.md, 20–36](../../../docs/user-guide/tests/SpectrumLimits.md#L20-L36), przydatny do testowania ogólnego algorytmu. Ocenę włącznie z końcami wykonać na oryginalnej linii, ograniczając zakres zapytań. Przetestować oba kierunki skoku oraz oba końce `from` i `to`. Tu w obu wywołaniach musi pozostać −2 dB.

### S2 · P1 · Korekcja toru pomiarowego pomija częstotliwości wewnątrz przedziału

[Dane próby](repro.py#L71-L72) · [Wynik](wyniki.txt#L3)

**Błąd metody.** W [spectrum_limits.rs, 351–375](../../../crates/application/src/validate/spectrum_limits.rs#L351-L375) i [spectrum_limits.rs, 383–399](../../../crates/application/src/validate/spectrum_limits.rs#L383-L399) współczynnik sondy lub kabla jest dodawany dla częstotliwości zapisanej w wierszu. Dla `swept` program sam uznaje położenie maksimum za nieznane wewnątrz przedziału i szuka tam ekstremów limitu w [mod.rs, 142–158](../../../crates/domain/src/spectrum/mod.rs#L142-L158) i [comparison.rs, 162–180](../../../crates/domain/src/spectrum/comparison.rs#L162-L180). Pomija zmienność korekcji w tym samym przedziale.

**Próba S2.** Dwa poziomy po 49 dBµV przy 1 i 2 MHz, limit 50 dBµV. Korekcja ma 0 dB na końcach i +10 dB przy 1,5 MHz. Program podaje `passed` i 1 dB zapasu. Jeśli maksimum w pierwszym przedziale leży przy 1,5 MHz, poziom skorygowany wynosi 59 dBµV. Jeśli leży przy 1 MHz i pozostałe poziomy są dostatecznie małe, przekroczenia może nie być. Te dane dopuszczają oba przypadki.

**Podstawa i poprawka.** [Keysight, Spectrum Analysis Basics, AN 150, rozdz. 2, opis detektora positive peak](https://www.keysight.com/content/dam/keysight/en/doc/gate/application-notes/5952-0292.pdf#page=33) wyjaśnia redukcję wielu odczytów do maksimum. Dla surowego maksimum M sprawdzić ekstrema `M + korekcja(f) − limit(f)` na całym przedziale, w tym w punktach załamania krzywych. Gdy możliwe są oba znaki albo brak części charakterystyki, zwrócić brak rozstrzygnięcia. Najdokładniej korygować ślad przed redukcją do maksimów.

### S3 · P1 · Jedna próbka może zaliczyć kilka niezmierzonych harmonicznych

[Dane próby](repro.py#L73-L74) · [Wynik](wyniki.txt#L4)

**Błąd pokrycia.** [comparison.rs, 89–96](../../../crates/domain/src/spectrum/comparison.rs#L89-L96) wyłącza kontrolę luk w trybie `harmonics_of`. [comparison.rs, 184–211](../../../crates/domain/src/spectrum/comparison.rs#L184-L211) wybiera dla każdej harmonicznej największy punkt w promieniu z [mod.rs, 153–158](../../../crates/domain/src/spectrum/mod.rs#L153-L158). Promień to co najmniej połowa szerokości pasma odbiornika. Ten sam punkt może wystąpić wielokrotnie, także poza pasmem przypisanym do danej harmonicznej.

**Próba S3.** Dla podstawy 50 Hz i limitów po 50 dBµV w pasmach 45–55, 95–105 i 145–155 Hz wystarcza jeden wiersz RMS 100 Hz, 40 dBµV, RBW 120 Hz. Odległość do obu skrajnych harmonicznych wynosi 50 Hz, czyli mniej niż 60 Hz. Wynik to `passed`. Dane są celowo nierozdzielcze. Zmierzenie sumarycznej odpowiedzi filtru nie identyfikuje trzech amplitud.

**Podstawa i poprawka.** [SpectrumLimits.md, 110–112](../../../docs/user-guide/tests/SpectrumLimits.md#L110-L112) wymaga wiersza dla każdej sprawdzanej harmonicznej. Dla harmonicznych prądu sieciowego znaczenie ma również definicja grupowania. Zob. [IEC 61000-4-7, zakres](https://webstore.iec.ch/en/publication/4226) i [Yokogawa, Harmonic Current International Standards, s. 3, rozdzielczość i grupowanie](https://cdn.tmi.yokogawa.com/1/9106/files/IEC_Harmonic_measurement_version_rev0.pdf#page=3). Rozdzielić listę wyników według numeru harmonicznej od surowego widma. Dla listy żądać jednoznacznego przypisania z tolerancją częstotliwości. Dla nierozdzielonego śladu zgłosić brak danych dla 50 i 150 Hz.

### S4 · P1 · Stosunek RBW nie daje ogólnego ograniczenia błędu

[Dane próby](repro.py#L76-L82) · [Wynik](wyniki.txt#L5-L6)

**Błąd modelu odbiornika.** [mod.rs, 69–80](../../../crates/domain/src/spectrum/mod.rs#L69-L80) przyjmuje `20 log₁₀(B₂/B₁)` jako górną granicę wzrostu przy poszerzeniu filtru. [comparison.rs, 146–159](../../../crates/domain/src/spectrum/comparison.rs#L146-L159) na tej podstawie rozstrzyga wynik. Różnica dla krótkich impulsów nie ogranicza zmiany tłumienia tonu na zboczu filtru. Do tego potrzebna jest charakterystyka filtru i położenie tonu.

**Próba S4.** Przykład analityczny z dwoma idealnymi filtrami Gaussa, każdy o pełnej szerokości B przy spadku 6 dB. Odpowiedź w dB wynosi `−24(Δf/B)²`, co daje −6 dB dla `Δf = B/2`. Ton 57 dBµV przy 50,060 MHz leży 60 kHz za końcem ocenianego przedziału 49,950–50,000 MHz. Porównuję wskazanie odbiornika na końcu przedziału, limit 50 dBµV, detektor peak.

| Dane wejściowe | Odczyt przy 50 MHz | Ocena dla wymaganych 120 kHz |
|---|---:|---|
| RBW 100 kHz | 57 − 8,64 = 48,36 dBµV | po dodaniu 1,584 dB otrzymujemy 49,944 dBµV i `passed` |
| RBW 120 kHz | 57 − 6,00 = 51,00 dBµV | `failed` |

**Podstawa i poprawka.** [Rohde & Schwarz, Understanding basic spectrum analyzer operation, RBW](https://www.rohde-schwarz.com/us/products/test-and-measurement/essentials-test-equipment/spectrum-analyzers/understanding-basic-spectrum-analyzer-operation_256005.html) opisuje gaussowski kształt filtrów. [Tektronix, Real-Time Spectrum Analysis for EMI Diagnostics, Measurement bandwidth](https://www.tek.com/vn/documents/application-note/real-time-spectrum-analysis-emi-diagnostics) rozróżnia definicje szerokości pasma. Próba obala ogólną gwarancję, bez przypisywania modelu Gaussa konkretnemu odbiornikowi. Przy różnych RBW domyślnie zwrócić brak rozstrzygnięcia, chyba że znana metoda i dane uzasadniają przeliczenie. Raportować zapas po korekcie i osobno surowy odczyt.

### S5 · P1 · Ujemna rezerwa projektu pozwala zaliczyć przekroczenie

[Dane próby](repro.py#L179-L183) · [Wynik](wyniki.txt#L37-L38)

**Błąd walidacji.** [harmonic_limits.rs, 143–156](../../../crates/application/src/validate/emc/harmonic_limits.rs#L143-L156) najpierw sprawdza `margin ≥ designMarginDb`. Schemat w [harmonic_limits.rs, 176–191](../../../crates/application/src/validate/emc/harmonic_limits.rs#L176-L191) dopuszcza ujemną wartość. W próbie S5 poziom 52, limit 50, zapas −2 dB. Dla `designMarginDb = 0` jest `failed`, a dla −3 program podaje `passed` i `at_or_below_limit_screen`. Podtest jest opcjonalny, domyślnie wyłączony.

**Podstawa i poprawka.** [EMCValidator.md, 219](../../../docs/user-guide/tests/EMCValidator.md#L219) definiuje każdy ujemny zapas jako przekroczenie. Drugi walidator już sprawdza nieujemność w [comparison.rs, 80–89](../../../crates/domain/src/spectrum/comparison.rs#L80-L89). [ILAC G8:09/2019](https://ilac.org/publications-and-resources/ilac-guidance-series/) opisuje potrzebę jasnej reguły decyzyjnej. Tu konkretną regułę definiuje sam projekt. Wymagać minimum 0 w schemacie i kodzie, a przekroczenie limitu oceniać przed rezerwą. Dodać przypadki −3, 0 i +3 dB oraz równość z limitem.

<a id="pcb"></a>
## Geometria PCB, obsada i połączenia

### L1 · P1 · Podział prostej ścieżki usuwa wykryty przesłuch

[Dane próby](repro.py#L135-L138) · [Wynik](wyniki.txt#L7-L8)

**Błąd geometrii.** [crosstalk.rs, 91–95](../../../crates/application/src/validate/emc/crosstalk.rs#L91-L95) odrzuca każdy segment krótszy od `minParallelMm` przed wyszukaniem sąsiadów. [crosstalk.rs, 132–140](../../../crates/application/src/validate/emc/crosstalk.rs#L132-L140) stosuje próg ponownie do pojedynczej pary odcinków. Wynik zależy od sposobu zapisu ścieżki w KiCadzie.

**Próba L1.** Dwie równoległe ścieżki CLK i ADC na F.Cu, każda szeroka na 0,20 mm. Odległość osi 0,30 mm daje 0,10 mm między krawędziami. Dla h = 0,21 mm próg programu to 3h = 0,63 mm. Jeden odcinek 12 mm na każdej sieci daje `failed`. Trzy współliniowe odcinki po 4 mm na każdej sieci dają `passed`. Fizyczna miedź jest identyczna.

**Podstawa i poprawka.** [Analog Devices AN-333, s. 8, Crosstalk, rys. 16](https://www.analog.com/media/en/technical-documentation/application-notes/an-333.pdf#page=8) omawia zależność sprzężenia od geometrii i długości wspólnego przebiegu. [EMCValidator.md, 199](../../../docs/user-guide/tests/EMCValidator.md#L199) mówi o długości równoległego biegu. Scalać przylegające współliniowe odcinki lub połączyć ciągłe przedziały sprzężenia wzdłuż tej samej pary tras przed zastosowaniem progu 5 mm. Sprawdzić także podział tylko jednej ścieżki i rzeczywistą przerwę między odcinkami.

### L2 · P1 · Opis ekranowania cewki wyłącza analizę przetwornicy

[Dane próby](repro.py#L139-L141) · [Wynik](wyniki.txt#L9-L11)

**Błąd klasyfikacji.** [classify.rs, 128–134](../../../crates/application/src/validate/emc/classify.rs#L128-L134) odrzuca opis zawierający `SHIELD`. Z wyniku korzystają zarówno [inductor_leakage.rs, 35–45](../../../crates/application/src/validate/emc/inductor_leakage.rs#L35-L45), jak i [converter_loop.rs, 58–70](../../../crates/application/src/validate/emc/converter_loop.rs#L58-L70). Oznaczenie ekranowania wpływa przez to na rozpoznanie całej przetwornicy. Wzorzec pasuje również do `Unshielded`.

**Próba L2.** Identyczny buck z U1, węzłem SW i L1, bez wejściowego kondensatora ceramicznego. Dla wartości `10uH` program ostrzega o brakującym kondensatorze. Zarówno `10uH Shielded`, jak i `10uH Unshielded` dają `passed` bez tej uwagi.

**Podstawa i poprawka.** [Analog Devices AN-136, układ buck i pętla o dużym di/dt](https://www.analog.com/en/resources/app-notes/an-136.html) identyfikuje szybki obwód obejmujący kondensator wejściowy i przełączniki. Ekranowanie dławika wyjściowego nie usuwa tej pętli. Rozpoznawać funkcję cewki na podstawie topologii i typu elementu. Osobną cechę ekranowania stosować do oceny pola rozproszonego. We wszystkich trzech próbach zachować ostrzeżenie o wejściu.

### L3 · P1 · Elementy DNP zaliczają kontrolę odsprzęgania i filtru wejścia

[Dane próby](repro.py#L142-L149) · [Wynik](wyniki.txt#L12-L20)

**Błąd obsady.** Informacja o wyłączeniu elementu z montażu jest dostępna w [mod.rs, 359–363](../../../crates/application/src/validate/emc/mod.rs#L359-L363) i [model.rs, 275–277](../../../crates/application/src/validate/emc/model.rs#L275-L277). [decoupling.rs, 62–84](../../../crates/application/src/validate/emc/decoupling.rs#L62-L84) zbiera wszystkie kondensatory do masy, a [io_filtering.rs, 47–62](../../../crates/application/src/validate/emc/io_filtering.rs#L47-L62) wszystkie rozpoznane filtry. W [esd_path.rs, 63–70](../../../crates/application/src/validate/emc/esd_path.rs#L63-L70) lista TVS ma tę samą cechę. Z kolei [port_protection.rs, 266–274](../../../crates/application/src/validate/emc/port_protection.rs#L266-L274) prawidłowo filtruje po `is_fitted`.

**Próba L3.** Dla odsprzęgania jedynym elementem jest C1 = 100 nF między VDD i GND. Dla obu testów złącza jedyną ochroną jest D1 opisana jako TVS między RAW i GND.

| Podtest | Element usunięty | Element DNP | Element montowany |
|---|---|---|---|
| `decoupling` | `failed` | **`passed`** | `passed` |
| `io-filtering` | `failed` | **`passed`** | `passed` |
| `port-protection` | `failed` | `failed` | `passed` |

**Podstawa i poprawka.** [KiCad 10, PCB Editor, atrybut Do not populate i pliki pozycji](https://docs.kicad.org/10.0/en/pcbnew/pcbnew.html) definiuje wyłączenie z obsady. Funkcję zamontowanych elementów opisują [TI, SN65MLVD202A, Layout Guidelines](https://www.ti.com/lit/ds/symlink/sn65mlvd202a.pdf#page=27) i [TI SLVA680A, ESD Protection Layout Guide](https://www.ti.com/lit/an/slva680a/slva680a.pdf#page=4). Przy rozpoznawaniu funkcji elektrycznych uwzględniać wyłącznie zamontowane elementy. Zachować fizyczne pola lutownicze przy ocenie miedzi i odległości. Wariant DNP powinien dać te same wyniki funkcjonalne co usunięcie elementu.

### L4 · P1 · Ochrona portu zależy od pierwszej odwiedzonej gałęzi i nazwy sieci

[Dane próby](repro.py#L150-L158) · [Wynik](wyniki.txt#L21-L25)

**Dwa błędy w jednej decyzji.** [port_protection.rs, 262–297](../../../crates/application/src/validate/emc/port_protection.rs#L262-L297) zapisuje w `seen` tylko nazwę sieci, choć wynik `is_held` zależy od napotkanych elementów. Dodatkowo [port_protection.rs, 232–255](../../../crates/application/src/validate/emc/port_protection.rs#L232-L255) akceptuje nieznane R jako wystarczające, a po takim R rozpoznanie zasilania lub nieczytelnej pojemności wystarcza do przerwania poszukiwań.

**Próby L4.**

1. J1 → równolegle 0 Ω i 10 kΩ → OUT → U1. Na OUT jest 100 nF do masy. Gdy program napotka najpierw 0 Ω, ostrzega. Po zamianie wyłącznie oznaczeń R1 i R2 przy zachowaniu kolejności obiektów w pliku, połączeń, wartości i położenia fizycznego zwraca `passed`. Idealne `0 Ω ∥ 10 kΩ = 0 Ω`. Dla obu zapisów istnieje droga omijająca rezystor.
2. J1 → R1 → VDD → U1, bez kondensatora i ogranicznika. Dla 0 Ω jest ostrzeżenie, przy 10 Ω lub `unknown` jest `passed`. Samo nazwanie szyny VDD nie określa jej impedancji ani pojemności.

**Podstawa i poprawka.** [EMCValidator.md, 201](../../../docs/user-guide/tests/EMCValidator.md#L201) mówi o kombinacji co najmniej 10 Ω i 100 nF. [ST AN5612, sekcje o kondensatorze i rezystorze szeregowym, rys. 7–8](https://www.st.com/resource/en/application_note/an5612-esd-protection-of-stm32-mcus-and-mpus-stmicroelectronics.pdf#page=9) omawia warunki i ograniczenia obu rozwiązań. W grafie najpierw połączyć węzły zwarte. Dla każdej sieci zachować również drogę o słabszej ochronie i ponowić ocenę, gdy taka droga się pojawi. Nieczytelną wartość oznaczyć jako brak danych. Regresja powinna wymagać tej samej oceny po permutacji elementów. Samo spełnienie reguły RC nadal wymaga weryfikacji obciążenia i napięcia na pinie.

### L5 · P1 · Przelotka bez połączenia z płaszczyznami zalicza drogę powrotną

[Dane próby](repro.py#L159-L164) · [Wynik](wyniki.txt#L26-L28)

**Błąd topologii.** [returns.rs, 56–81](../../../crates/application/src/geometry/returns.rs#L56-L81) klasyfikuje warstwy na podstawie globalnego wypełnienia. [returns.rs, 162–197](../../../crates/application/src/geometry/returns.rs#L162-L197) sprowadza przelotki masy do punktów XY, tracąc tożsamość wysp, zakres warstw i styk z miedzią. [return_path.rs, 38–48](../../../crates/application/src/validate/emc/return_path.rs#L38-L48) wykorzystuje odległość do tych punktów.

**Próba L5.** Sygnał CLK przechodzi z F.Cu na B.Cu przy x = 50 mm. Masy na In1.Cu i In2.Cu kończą się odpowiednio na x = 49,5 i zaczynają na x = 50,5 mm. Dodana przelotka ma średnicę 0,6 mm i środek x = 50 mm, pozostaje więc 0,2 mm przerwy z każdej strony. Bez niej wynik to `failed`. Wystarczy dodać ją 0,8 mm od sygnału, by `AGND` lub nawet niepołączona `GND` dała `passed`. To intencjonalnie niekompletna geometria sprawdzająca tylko tę regułę.

**Podstawa i poprawka.** [TI SPRACP4A, § 2.4, rys. 2-5–2-7](https://www.ti.com/lit/an/spracp4a/spracp4a.pdf#page=6) uzasadnia ciągłość odniesienia i łączenie odpowiednich płaszczyzn. Najpierw ustalić lokalne odniesienie po obu stronach przejścia, później sprawdzić, czy kandydat rzeczywiście łączy właściwe obszary. Przy zmianie potencjału odniesienia potrzebna jest osobna ocena drogi dla prądu zmiennego. Nie proponować zwierania rozdzielonych mas. Bez danych o wypełnieniu zgłosić ograniczenie analizy.

### L6 · P2 · Pole miedzi węzła SW jest liczone podwójnie

[Dane próby](repro.py#L176-L178) · [Wynik](wyniki.txt#L35-L36)

**Błąd geometrii.** [switching_copper.rs, 21–58](../../../crates/application/src/validate/emc/switching_copper.rs#L21-L58) dodaje `długość × szerokość` każdej ścieżki do pola wypełnienia tej samej sieci. Wspólna część miedzi na tej samej warstwie występuje w sumie dwa razy.

**Próba L6.** Prostokąt 16 × 5 mm na F.Cu ma 80 mm² i daje ostrzeżenie. Umieszczenie w nim całej ścieżki SW o długości osi 14 mm i szerokości 2 mm, łącznie z zakończeniami, pozostawia 80 mm² fizycznej miedzi. Program podaje 108 mm² i `failed`, ponieważ przekroczył własny próg 100 mm².

**Podstawa i poprawka.** [TI SLYT682, s. 6, pole węzła SW i sprzężenie pojemnościowe](https://www.ti.com/lit/an/slyt682/slyt682.pdf#page=6) uzasadnia ograniczanie fizycznej powierzchni. Liczyć pole sumy geometrycznej wypełnień, obrysów ścieżek i padów osobno na każdej warstwie. Osobno opisać sposób agregacji warstw. Z samej powierzchni nie wynika proporcjonalny poziom promieniowania w dBµV/m.

### L7 · P2 · Średnia impedancja maskuje dwa długie odcinki poza tolerancją

[Dane próby](repro.py#L186-L192) · [Wynik](wyniki.txt#L65-L66)

**Ograniczenie udokumentowanego kryterium.** [impedance.rs, 145–166](../../../crates/application/src/field/impedance.rs#L145-L166) oblicza średnią ważoną długością. [pair_impedance.rs, 286–296](../../../crates/application/src/validate/emc/pair_impedance.rs#L286-L296) i [pair_impedance.rs, 315–368](../../../crates/application/src/validate/emc/pair_impedance.rs#L315-L368) stosują tolerancję do średniej. Zakres lokalny pojawia się w opisie. To zgodne z [EMCValidator.md, 204](../../../docs/user-guide/tests/EMCValidator.md#L204), ale mało czułe na nieciągłości.

**Próba L7 z Elmerem.** Para 72 mm na F.Cu, rozstaw osi 0,72 mm, odległość do In1.Cu 0,21 mm, εr = 4,4. Cel zadany jawnie 90 Ω ±10%, przedział 81–99 Ω.

| Szerokość każdej ścieżki na kolejnych 36 mm | Średnia | Zakres raportowany | Status |
|---|---:|---:|---|
| 0,36 / 0,36 mm | 90,1 Ω | ok. 90 Ω | `passed` |
| 0,18 / 0,57 mm | 95,4 Ω | 62–129 Ω | `passed` |

W drugiej próbie obie połowy leżą poza tolerancją. Dla idealnego skoku pomiędzy dwiema liniami wartość bezwzględna napięciowego współczynnika odbicia wynosi w przybliżeniu `|129 − 62| / (129 + 62) = 0,35`. To lokalne przybliżenie. S₁₁ całej trasy zależy również od częstotliwości, długości, strat i zakończeń.

**Podstawa i poprawka.** [TI SLLA414A, § 3.1](https://www.ti.com/lit/an/slla414a/slla414a.pdf#page=5) i [TI SLLA104A, s. 4, odbicia przy zmianie impedancji](https://www.ti.com/lit/an/slla104a/slla104a.pdf#page=4). Oprócz średniej pokazywać największy skok, długość poza tolerancją i położenie tych odcinków. W drugim przypadku zwrócić przynajmniej ostrzeżenie. Rozróżnić cel dla średniej od tolerancji lokalnej i uwzględnić długość elektryczną krótkich przewężeń.

### L8 · P3 · Częstotliwości rezonansu są przypisywane nawet rozłącznym rzutom płaszczyzn

[Dane próby](repro.py#L165-L167) · [Wynik](wyniki.txt#L29-L30)

**Ograniczenie informacji pomocniczej.** [cavity.rs, 27–75](../../../crates/application/src/validate/emc/cavity.rs#L27-L75) stosuje poprawny dla idealnej prostokątnej pary wzór `fₘₙ = c/(2√εr) · √[(m/L)² + (n/W)²]`. Długość i szerokość pochodzą z obrysu całej płytki. [planes.rs, 9–31](../../../crates/application/src/geometry/planes.rs#L9-L31) sprawdza procent pokrycia warstw osobno, bez ich przecięcia. Próg 25% jest w [returns.rs, 21–22](../../../crates/application/src/geometry/returns.rs#L21-L22).

**Próba L8.** Płytka 100 × 50 mm, εr = 4,6 między In1.Cu i In2.Cu. Obie strefy mają po 35 × 48 mm, czyli 33,6% powierzchni. Gdy strefy pokrywają się, program podaje f₁₀ = 698,9 MHz, f₀₁ = 1397,8 MHz i f₁₁ = 1562,8 MHz. Po przesunięciu jednej do x = 64–99 mm przy drugiej w x = 1–36 mm podaje dokładnie to samo. Dla wspólnego prostokąta 35 × 48 mm pierwsze dwa mody osiowe tego modelu wyniosłyby ok. 2,00 i 1,46 GHz. Przy zerowym przecięciu nie ma podstaw do przypisywania tej parze modelu pełnej wnęki.

**Podstawa i poprawka.** [LearnEMC, Resonant Frequencies of Rectangular Circuit Board Planes](https://learnemc.com/ext/calculators/cavity_resonance/pcb-res.html) podaje geometrię i ograniczenia modelu. [Clemson, Radiated Emissions from Populated Printed Circuit Boards Due to Power Bus Noise, rys. 5](https://cecas.clemson.edu/cvel/pdf/EMCS04-396.pdf#page=3) omawia również tłumienie. Wyznaczyć wspólny obszar odniesienia i jego wymiary. Dla rozłącznych lub silnie nieregularnych wypełnień pominąć liczbę i wyjaśnić przyczynę. Ten podtest przekazuje wyłącznie wskazówkę, gdzie szukać rezonansu.

### L9 · P2 · Obliczenie różnicy opóźnień pomija asymetryczne przelotki

[Dane próby](repro.py#L168-L172) · [Wynik](wyniki.txt#L31-L32)

**Ograniczenie modelu.** [diff_pair_skew.rs, 42–99](../../../crates/application/src/validate/emc/diff_pair_skew.rs#L42-L99) używa tylko długości ścieżek i stałych 5,5 ps/mm na powierzchni oraz 7 ps/mm wewnątrz. Próg m.in. dla PCIe wynosi 5 ps, a wybór protokołu pochodzi z nazwy w [roles.rs, 244–270](../../../crates/domain/src/net/roles.rs#L244-L270).

**Próba L9.** Dwie linie PCIE_P i PCIE_N mają po 20 mm ścieżek na warstwach zewnętrznych. Tylko pierwsza przechodzi z F.Cu na B.Cu i z powrotem. Wynik `passed` odpowiada różnicy 0 ps w modelu. Dodanie 2 mm w płaszczyźnie powoduje `failed` dla 11 ps. Skalę pominiętego składnika pokazuje przybliżenie `2 × (0,21 + 1,065 + 0,21) mm × 7 ps/mm ≈ 20,8 ps`. Użyłem wyłącznie grubości dielektryków i współczynnika z programu. Rzeczywista odpowiedź przelotki zależy też od pól lutowniczych, otworów w płaszczyznach i drogi powrotnej.

**Podstawa i poprawka.** [TI SLAAE45, s. 4, zalecenia dla przelotek PCIe Gen 4](https://www.ti.com/lit/an/slaae45/slaae45.pdf#page=4) wskazuje wzrost długości oraz potrzebę symetrii. Dodać kontrolę liczby i zakresu przejść. Przy braku wiarygodnego modelu zgłosić niepewność przekraczającą możliwy budżet zamiast deklarować dokładność 5 ps. Próg protokołu powinien mieć jawne źródło dla wersji interfejsu albo opis, że jest celem projektu.

### L10 · P2 · Wynik kontroli przelotek masy zmienia się po obrocie o 180°

[Dane próby](repro.py#L173-L175) · [Wynik](wyniki.txt#L33-L34)

**Błąd próbkowania.** [via_stitching.rs, 16–18](../../../crates/application/src/validate/emc/via_stitching.rs#L16-L18) i [via_stitching.rs, 104–139](../../../crates/application/src/validate/emc/via_stitching.rs#L104-L139) badają punkty co 2 mm od narożnika obwiedni. Raport nazywa największy znaleziony dystans odległością najdalszej miedzi. [mod.rs, 420–425](../../../crates/application/src/validate/emc/mod.rs#L420-L425) prawidłowo przelicza falę w jednorodnym dielektryku. Dla 500 MHz, εr = 4,4 i ustawień domyślnych `λ/20 ≈ 14,29 mm`.

**Próba L10.** Dwa kwadraty GND 11 × 11 mm na F.Cu i B.Cu oraz jedna łącząca przelotka 0,4 mm od dwóch krawędzi. Najdalszy narożnik leży w odległości `10,6√2 ≈ 14,99 mm`. Program w jednym położeniu zwraca 13,6 mm i `passed`, bo ostatnia próbka jest po 10 mm w każdej osi. Po obrocie układu względem środka kwadratu zwraca 15,0 mm i `warning`. Domyślna reguła powinna ostrzec w obu próbach.

**Podstawa i poprawka.** [EMCValidator.md, 196](../../../docs/user-guide/tests/EMCValidator.md#L196) definiuje odległość od miedzi do najbliższego połączenia. [TI SNAA408, s. 9](https://www.ti.com/lit/an/snaa408/snaa408.pdf#page=9) omawia z kolei rozstaw przelotek w szeregu. Są to różne wielkości. Uwzględnić wierzchołki i krawędzie stref oraz zagęszczać próbki tam, gdzie błąd może zmienić decyzję. Dla jednej przelotki i prostokąta wystarczą narożniki. Dla wielu kandydatów można obliczać maksimum odległości w komórkach Voronoia przyciętych do wypełnienia.

<a id="obwody"></a>
## Symulacje obwodów i odporność portów

### C1 · P1 · Interpolacja pomija rezonans dokładnie na sprawdzanej harmonicznej

[Dane próby](repro.py#L195-L211) · [Wynik](wyniki.txt#L47-L48)

**Błąd metody numerycznej.** [frequency_response.rs, 25–30](../../../crates/application/src/validate/frequency_response.rs#L25-L30) ustala domyślnie 200 punktów na dekadę. [netlist.rs, 171–180](../../../crates/domain/src/circuit/netlist.rs#L171-L180) zleca `.ac dec`. W [frequency_response.rs, 219–236](../../../crates/application/src/validate/frequency_response.rs#L219-L236) wybór harmonicznych następuje po symulacji. [response.rs, 82–111](../../../crates/domain/src/circuit/response.rs#L82-L111) interpoluje liniowo logarytm amplitudy względem logarytmu częstotliwości. Interpolacja nie odtworzy maksimum wyższego od obu próbek.

**Próba C1 i obliczenie kontrolne.** Idealne szeregowe RLC z wyjściem na R. R = 0,42 Ω, L = 10 µH, C = 1/[(2π · 1 MHz)² L] ≈ 2,53303 nF. Wzmocnienie wynosi `R / √[R² + (ωL − 1/(ωC))²]`. Przy 1 MHz reaktancje się znoszą, więc wzmocnienie wynosi dokładnie 1, czyli 0 dB. Dobroć `ω₀L/R ≈ 149,6`. Początek zakresu `1 MHz × 10^(−1/400)` umieszcza rezonans w połowie kroku logarytmicznego domyślnej siatki. Zakres obejmuje jedną dekadę, `harmonics_of = 1 MHz`, limit −3 dB.

| Punkty na dekadę | Odpowiedź dla 1 MHz | Ocena |
|---:|---:|---|
| 200 | −5,98403 dB | `passed` |
| 400 | −0,0000337 dB | `failed` |
| rozwiązanie analityczne | 0 dB | przekroczenie o 3 dB |

**Podstawa i poprawka.** [OpenStax, University Physics II, § 15.5](https://openstax.org/books/university-physics-volume-2/pages/15-5-resonance-in-an-ac-circuit) podaje warunek rezonansu, a [ngspice, § 11.3.1](https://ngspice.sourceforge.io/docs/ngspice-manual.pdf#page=329) definiuje siatkę `.ac dec`. [FrequencyResponse.md, 44–48](../../../docs/user-guide/tests/FrequencyResponse.md#L44-L48) wspomina o gęstości próbkowania. Dla dyskretnego żądania rozwiązać obwód również dokładnie w `n·f₀`. Dla całego pasma sprawdzać zbieżność ekstremów po zagęszczeniu i wskazywać niepewność. Stałe podwojenie liczby punktów rozwiązuje tylko tę konkretną próbę.

### C2 · P2 · Opis udaru miesza przebieg generatora i przebieg po sprzężeniu

[Dane próby](repro.py#L251-L288) · [Wynik dla kroku Δt](wyniki.txt#L51-L56) · [Wynik dla kroku Δt/2](wyniki.txt#L58-L63)

**Błąd opisu i luka w testach.** [PortImmunity.md, 48–51](../../../docs/user-guide/tests/PortImmunity.md#L48-L51) przypisuje 1,2/50 µs napięcia jałowego oraz 8/20 µs prądu zwarcia wszystkim trzem ścieżkom. [disturbance.rs, 81–107](../../../crates/domain/src/circuit/disturbance.rs#L81-L107) i [disturbance.rs, 217–232](../../../crates/domain/src/circuit/disturbance.rs#L217-L232) wprowadzają różne układy sprzęgające. [simulation.rs, 235–250](../../../crates/cli/tests/simulation.rs#L235-L250) sprawdza amplitudy z tolerancją 10%, bez sprawdzania czasu czoła i czasu trwania.

**Próba C2.** Generator ustawiony na +1 kV, bez dodatkowego źródła zasilania. Przez publiczne API `c.disturb` i ngspice zmierzyłem odpowiedź na wyjściu modelu przy obciążeniu 1 MΩ dla napięcia i 1 mΩ dla prądu. Dla napięcia `Tf = 1,67(t₉₀ − t₃₀)`, `Td = Tw`. Dla prądu `Tf = 1,25(t₉₀ − t₁₀)`, `Td = 1,18 Tw`, z mnożnikiem 1,04 w ścieżce 12 Ω. Tw to szerokość pierwszego impulsu na poziomie połowy amplitudy.

| Wariant w kodzie | Umax [V] | U, Tf / Td [µs] | Imax [A] | I, Tf / Td [µs] | Nominalne Tf / Td prądu po sprzężeniu [µs] |
|---|---:|---:|---:|---:|---:|
| 2 Ω, 18 µF | 1008,87 | 1,479 / 49,777 | 483,24 | 7,037 / 16,614 | 8 / 20 |
| 12 Ω, 9 µF + 10 Ω | 999,91 | 1,467 / 50,002 | 82,97 | 2,720 / 22,052 | 2,5 / 25 |
| 42 Ω, 0,5 µF + 40 Ω | 999,88 | 1,467 / 49,993 | 21,95 | 1,456 / 14,037 | 1,3 / 13 |

**Ocena.** Czasy prądu mieszczą się w tolerancjach dla wskazanych konfiguracji, odpowiednio ±20%, ±30% i ±30%. Wariant 42 Ω wymaga sprecyzowania połączenia. Dla sprzężenia pojemnościowego tabelaryczne 87 A przy 4 kV odpowiada 21,75 A przy przeskalowaniu do 1 kV według przypisu a. Test kodu celuje w 23,8 A z dzielenia 1000/42. Dla napięcia w tym wariancie 49,993 µs jest blisko granicy. Dla linii względem PE 38 µs +30% daje 49,4 µs, a dla linia–linia 42 µs +30% daje 54,6 µs. Wynik przekracza pierwszy próg i mieści się w drugim. Model upraszcza sieć sprzęgająco-odsprzęgającą (CDN), a tabela zakłada idealny generator i zawiera zastrzeżenie w przypisie c. To porównanie diagnostyczne. Zmniejszenie kroku o połowę zmieniło raportowane czasy najwyżej o 0,002 µs.

**Podstawa i poprawka.** [IEC 61000-4-5:2014, rys. 2–3 i tab. 2, 4–6, kopia dostępna w ITU](https://www.itu.int/en/ITU-D/Technology/Documents/Events2016/CI_Training_ARB_Tunis_April16/Session8/IEC_61000-4-5_2014.pdf#page=23) i [tab. 8, linie niesymetryczne](https://www.itu.int/en/ITU-D/Technology/Documents/Events2016/CI_Training_ARB_Tunis_April16/Session8/IEC_61000-4-5_2014.pdf#page=31). Przypisać do wariantu topologię, punkt obserwacji i właściwą tabelę. Sprawdzać amplitudy oraz czasy przy rozwarciu i zwarciu. Zachować rozróżnienie między parametrami samego generatora a przebiegiem na porcie urządzenia.

### C3 · P2 · Domyślna energia EFT obejmuje trzy impulsy

[Dane próby](repro.py#L212-L217) · [Wynik](wyniki.txt#L49-L50)

**Ograniczenie jawnie opisane w programie.** [disturb.rs, 14–23](../../../crates/application/src/circuit/disturb.rs#L14-L23) i [disturb.rs, 132–155](../../../crates/application/src/circuit/disturb.rs#L132-L155) ustawiają trzy impulsy co 10 µs. [disturbance.rs, 234–252](../../../crates/domain/src/circuit/disturbance.rs#L234-L252) stosuje domyślnie 33 nF dla zasilania. [port_immunity.rs, 340–355](../../../crates/application/src/validate/port_immunity.rs#L340-L355) i [port_immunity.rs, 426–439](../../../crates/application/src/validate/port_immunity.rs#L426-L439) dodają uwagę o krótkiej serii, zachowując możliwość zaliczenia kryterium energii.

**Próba C3.** Dla 1 kV, 100 kHz, zasilania ustawionego na 0 V, sprzężenia 33 nF i rezystora 50 Ω otrzymałem 0,552 mJ po trzech impulsach i 13,8 mJ po 75 impulsach w każdej polaryzacji. Przy przykładowym progu 1 mJ pierwszy przypadek daje `passed`, drugi `failed`. Oba wyniki odpowiadają zadanemu czasowi. Współczynnik 25 dotyczy tej próby, a elementy nieliniowe i akumulacja ładunku mogą go zmienić.

**Podstawa i poprawka.** [TI SBAA548A, § 3.1](https://www.ti.com/lit/an/sbaa548a/sbaa548a.pdf#page=9) opisuje 75 impulsów w 15 ms przy 5 kHz lub w 0,75 ms przy 100 kHz oraz powtarzanie paczek. [ETSI EN 301 489-1 V2.2.3, § 9.4.2](https://www.etsi.org/deliver/etsi_en/301400_301499/30148901/02.02.03_60/en_30148901v020203p.pdf#page=25) dla wejścia zasilania DC objętego testem wskazuje 0,5 kV i 5 kHz, dla xDSL 0,5 kV i 100 kHz. W kryterium energii jawnie rozróżnić jeden impuls, fragment, paczkę i serię paczek. Wymagać zgodności okna obliczeń z oknem limitu. Dla limitu na pełną paczkę wynik po trzech impulsach pozostawić otwarty, chyba że już przekroczono dopuszczalną energię strat.

### C4 · Kontrola dodatnia · Przebieg kontaktowego ESD przy +4 kV

[Dane próby](repro.py#L251-L291) · [Wynik dla kroku Δt](wyniki.txt#L57) · [Wynik dla kroku Δt/2](wyniki.txt#L64)

**Wynik zgodny z wartościami odniesienia w badanym przypadku.** [disturbance.rs, 64–70](../../../crates/domain/src/circuit/disturbance.rs#L64-L70), [disturbance.rs, 208–216](../../../crates/domain/src/circuit/disturbance.rs#L208-L216) i [disturbance.rs, 278–291](../../../crates/domain/src/circuit/disturbance.rs#L278-L291) tworzą dwa składniki prądu oraz gałąź 150 pF / 330 Ω. Sprawdziłem prąd modelu w obciążeniu 1 mΩ. Początek okna czasu wyznaczyłem na pierwszym przekroczeniu 10% pierwszego szczytu. Czas narastania liczę od 10% do 90%.

| Parametr | Wartość nominalna dla 4 kV | Model |
|---|---:|---:|
| Pierwszy szczyt | 15 A | 14,914 A |
| Czas narastania | 0,8 ns | 0,816 ns |
| Maksimum w oknie 10–40 ns, Ip2 | 9 A | 8,979 A |
| Prąd po 30 ns | 8 A | 8,008 A |
| Prąd po 60 ns | 4 A | 4,021 A |

**Podstawa i zakres.** [TI SLVUAH6, rys. 1 i tabela 3 na s. 2](https://www.ti.com/lit/ug/slvuah6/slvuah6.pdf#page=2) przedstawia cztery klasyczne parametry. Dla [IEC 61000-4-2:2025, wyd. 3](https://webstore.iec.ch/en/publication/68954) dodatkowy Ip2 zweryfikowałem według [zestawienia zmian tabeli 3 przez laboratorium ICX](https://icxlab.my/insights-iec-61000-4-2-2025-esd-generator-changes). Zmniejszenie kroku o połowę nie zmieniło pokazanych cyfr. Warto rozszerzyć [disturbance.rs, 335–353](../../../crates/domain/src/circuit/disturbance.rs#L335-L353) o Ip2 i pomiar 30/60 ns względem faktycznego przecięcia 10% zamiast stałego przesunięcia 0,8 ns. To kontrola kształtu impulsu na prawie zwartym porcie. Odpowiedź obciążonej płytki, sprzężenie do obudowy, inne poziomy i pełna procedura kalibracji wymagają osobnych dowodów.

### C5 · P2 · O zastosowaniu udaru i jego rodzaju nie rozstrzyga sama długość kabla

**Ograniczenie doboru scenariusza.** [product.rs, 31–37](../../../crates/application/src/product.rs#L31-L37) przechowuje długość i informację o ekranie. [port_protection.rs, 46–49](../../../crates/application/src/validate/emc/port_protection.rs#L46-L49) i [port_protection.rs, 135–144](../../../crates/application/src/validate/emc/port_protection.rs#L135-L144) przypominają o EFT powyżej 3 m, a o udarze powyżej 30 m, powołując się na normy ogólne. [Instrukcja przeglądu, wiersz o kablu na zewnątrz](../../../dist/.skills/pcbcraft-certification/tests.md#L25-L31) zaleca 42 Ω. [disturb.rs, 114–129](../../../crates/application/src/circuit/disturb.rs#L114-L129) oraz [disturbance.rs, 217–232](../../../crates/domain/src/circuit/disturbance.rs#L217-L232) dotyczą jednego rodzaju generatora kombinowanego. Brakuje modelu 10/700 µs.

**Przykład zastosowania.** Dla sprzętu podlegającego [ETSI EN 301 489-1 V2.2.3, § 9.8.1–9.8.2.3](https://www.etsi.org/deliver/etsi_en/301400_301499/30148901/02.02.03_60/en_30148901v020203p.pdf#page=28) symetryczny port sieci przewodowej przeznaczony do bezpośredniego podłączenia do kabla zewnętrznego wymaga w opisanym przypadku generatora 10/700 µs i poziomu 1 kV względem ziemi. W tym samym punkcie dla zewnętrznej linii niesymetrycznej przewidziano 1,2/50 µs. Granica powyżej 30 m występuje przy kablu wewnętrznym. Dla wejścia sieciowego AC są osobne postanowienia. Już zewnętrzny kabel 5 m pokazuje, czego może zabraknąć w samej wskazówce długościowej. W [§ 9.4.1 tej samej normy](https://www.etsi.org/deliver/etsi_en/301400_301499/30148901/02.02.03_60/en_30148901v020203p.pdf#page=25) kryterium długości dla EFT również zależy od rodzaju portu.

**Poprawka.** Zachować wskazówkę ogólną, ale do planu testów wprowadzić typ portu, symetrię, przeznaczenie wewnętrzne lub zewnętrzne, sposób sprzężenia oraz dokument i punkt odniesienia. Dla wymaganego przebiegu spoza modelu jawnie pokazać brak pokrycia. Sprawdzić w regresji dwa różne porty z kablem 5 m. Wybór 42 Ω w istniejącym modelu nie wytworzy impulsu 10/700 µs.

### C6 · P2 · Moc szczytowa TVS pomnożona przez 20 µs nie wyznacza ogólnego limitu energii

**Błąd zalecenia doboru danych.** [Instrukcja doboru parametrów TVS](../../../dist/.skills/pcbcraft-certification/tests.md#L40-L45) proponuje wzięcie mocy z krzywej dla 20 µs i przemnożenie jej przez 20 µs. [transient.rs, 294–309](../../../crates/domain/src/circuit/transient.rs#L294-L309) prawidłowo całkuje chwilowe `u(t)i(t)`. Trudność pojawia się przy ustaleniu, z czym porównać całkę.

**Sprawdzenie rachunku.** Dla 1 kW i prostokąta trwającego 20 µs otrzymujemy 20 mJ. Dla trójkąta o tej samej podstawie i szczycie otrzymujemy 10 mJ. Te przebiegi ilustrują wpływ kształtu. Wartość 20 µs w oznaczeniu 8/20 ma definicję czasową z C2 i nie jest czasem trwania równoważnego prostokąta. Przy doborze elementu liczą się ponadto prąd szczytowy, napięcie ograniczania, temperatura początkowa i powtarzalność narażenia.

**Podstawa i poprawka.** [ST TN1517, § 1.5–1.8](https://www.st.com/resource/en/technical_note/tn1517-faq-tvs-stmicroelectronics.pdf#page=3) definiuje szczytową moc dla określonego impulsu przez `Ipp · Vcl`. [ST, TVS clamping protection mode, rys. 3](https://www.st.com/resource/en/application_note/cd00003857-transil-clamping-protection-mode-stmicroelectronics.pdf#page=3) wiąże wykres z kształtem impulsu. Porównywać parametry dla tego samego przebiegu i warunków z karty. Jako limit energii stosować wartość gwarantowaną dla danego narażenia lub wynik uzasadnionego modelu cieplnego. Gdy dostępne jest tylko przybliżenie, opisać je jako cel projektowy i pozostawić wytrzymałość elementu do potwierdzenia.

<a id="radio"></a>
## Radio, ekspozycja i RED

### R1 · P1 · Przekroczenie λ/(2π) nie potwierdza warunków pola dalekiego

[Dane próby](repro.py#L220-L226) · [Wynik](wyniki.txt#L39)

**Ograniczenie modelu ekspozycji.** [radio.rs, 19–44](../../../crates/domain/src/radio.rs#L19-L44) stosuje `r = √[EIRP/(4πS)]` lub `r = √(30·EIRP)/E`, z mocą w watach. Obie zależności są prawidłowe dla fali płaskiej w swobodnej przestrzeni w odpowiednim kierunku. W [power.rs, 203–208](../../../crates/application/src/validate/radio_integration/power.rs#L203-L208) jest ostrzeżenie o założeniach. Jednak w [power.rs, 226–264](../../../crates/application/src/validate/radio_integration/power.rs#L226-L264) jedynym geometrycznym warunkiem dopuszczającym obliczenie jest `distance ≥ λ/(2π)`. [product.rs, 40–54](../../../crates/application/src/product.rs#L40-L54) nie zawiera rozmiaru anteny ani potwierdzenia warunków stosowalności.

**Próba R1.** Przy 2,4 GHz `λ/(2π) ≈ 1,99 cm`. Dla 20 dBm = 0,1 W i 10 W/m² formuła daje 2,82 cm. Deklarowane 3 cm skutkuje `passed`. Dla ilustracji, gdyby rzeczywista antena miała największy wymiar D = 0,40 m, często używane kryterium `2D²/λ` dawałoby ok. 2,56 m. Program nie ma danych, by rozróżnić takie zastosowania. Także mniejsza antena przy ciele wymaga sprawdzenia warunków stosowania wzoru. Z przykładu nie wynika rzeczywisty poziom ekspozycji w odległości 3 cm.

**Podstawa i poprawka.** [ITU-T K.91, opis stref pola](https://www.itu.int/rec/dologin_pub.asp?id=T-REC-K.91-201911-S%21%21PDF-E&lang=e&type=items#page=18) rozróżnia strefę reaktywną, promieniujące pole bliskie i pole dalekie. [ITU-R BS.1698-1, załącznik 1, § 2.1.2 i wzory 2–3](https://www.itu.int/dms_pubrec/itu-r/rec/bs/R-REC-BS.1698-1-202305-I%21%21PDF-E.pdf#page=8) podaje założenia i ograniczenia kryterium z D. To źródła fizyki pola, bez ustanawiania uniwersalnej granicy dla wyrobu RED. Oddzielić szacunek od potwierdzenia zakresu modelu. Bez uzasadnienia geometrii i warunków użycia podać wynik orientacyjny i otwarty status ekspozycji. W szczególności nie przedstawiać 2,82 cm jako potwierdzonej odległości bezpiecznej.

### R2 · P1 · Dwa nadajniki mogą przejść osobno przy przekroczeniu wspólnego poziomu odniesienia

[Dane próby](repro.py#L231-L238) · [Wynik](wyniki.txt#L42)

**Ograniczenie jawne w uwadze, pominięte w statusie.** [power.rs, 208–228](../../../crates/application/src/validate/radio_integration/power.rs#L208-L228) i [power.rs, 257–269](../../../crates/application/src/validate/radio_integration/power.rs#L257-L269) rozpatrują każdy wpis osobno. Tekst uprzedza, że emisje jednoczesne się sumują. W [opisie produktu](../../../docs/user-guide/product.md#L31) osobne wpisy oznaczają także alternatywne anteny i tryby. Automatyczne sumowanie wszystkich wpisów byłoby równie zawodne.

**Próba R2 i niezależny rachunek.** Sztuczny scenariusz do izolacji obliczenia ekspozycji. Dwa różne nadajniki pracują jednocześnie i ciągle przy 2,4 i 5 GHz, każdy z EIRP 35 dBm = 3,162 W. Dla porównania przyjmuję warunki fali płaskiej, wspólny punkt w kierunku maksymalnego promieniowania w odległości 0,20 m od obu anten oraz ten sam okres uśredniania. W tej próbie wyłączono limity mocy nadajnika. Dobór mocy nie stanowi przykładu dozwolonej konfiguracji pasma.

- Osobno `S = 3,162/(4π·0,20²) ≈ 6,29 W/m²`, poniżej 10 W/m². Wynik podtestu to `passed`.
- Dla równoczesnej pracy w tym modelu `Σ(Sᵢ/Sref,ᵢ) ≈ 1,26`. Przy zapisie przez pola `Eᵢ ≈ 48,70 V/m`, zatem `Σ(Eᵢ/61)² ≈ 1,27`. Różnica wynika z zaokrąglenia równoważnych poziomów w tabeli. Obie postacie wskazują potrzebę dalszej oceny. Przekroczenie poziomu odniesienia nie przesądza przekroczenia ograniczenia podstawowego.

**Podstawa i poprawka.** [Zalecenie Rady 1999/519/WE, załącznik III, tabela 2 i uwaga 2 oraz załącznik IV](https://eur-lex.europa.eu/legal-content/EN/TXT/PDF/?uri=CELEX%3A31999H0519#page=10) określa poziomy odniesienia, uśrednianie w dowolnych sześciu minutach dla tych częstotliwości i łączne traktowanie skutków termicznych. Te wartości pochodzą z przykładu w dokumentacji [RadioIntegration.md, 38–40](../../../docs/user-guide/tests/RadioIntegration.md#L38-L40). Dodać scenariusze równoczesności, jawne alternatywy, wspólne punkty oceny i udział czasu nadawania. Gdy jednoczesność jest nieznana, pokazać wyniki pojedyncze i brak rozstrzygnięcia dla całego urządzenia.

### R3 · P1 · Różne obrysy keepout po obu stronach wyłączają kontrolę strony modułu

[Dane próby](repro.py#L240-L248) · [Wynik](wyniki.txt#L43-L46)

**Błąd automatycznego rozpoznawania.** [antenna.rs, 169–198](../../../crates/application/src/validate/radio_integration/antenna.rs#L169-L198) zaczyna od obszaru na warstwie przeciwnej do modułu. Dodaje stronę modułu tylko przy dokładnej równości geometrii. W przeciwnym przypadku [antenna.rs, 210–222](../../../crates/application/src/validate/radio_integration/antenna.rs#L210-L222) nie dostaje do sprawdzenia zdefiniowanego tam zakazu.

**Próba R3.** W footprincie U1 obie strefy zabraniają ścieżek. B.Cu ma zakres x = 30–50 mm, a F.Cu najpierw 30–50, później 32–50 mm. W obu przypadkach y = 0–10 mm. Ścieżka CLK na F.Cu od x = 35 do 45 mm na y = 5 mm pozostaje w całości wewnątrz zakazu. Sprawdziłem ten sam plik niezależnie w KiCadzie.

| Zakres x na F.Cu | `RadioIntegration.antenna-keep-out` | `kicad-cli pcb drc` dla CLK |
|---|---|---|
| 30–50 mm | `failed` | 1 × `items_not_allowed` |
| 32–50 mm | **`passed`**, lista warstw pomija F.Cu | 1 × `items_not_allowed` |

**Podstawa i poprawka.** [KiCad 10, PCB Editor, Rule Areas](https://docs.kicad.org/10.0/en/pcbnew/pcbnew.html) określa zakazy dla wskazanych warstw. [Espressif, ESP32, Positioning a Module on a Base Board](https://docs.espressif.com/projects/esp-hardware-design-guidelines/en/latest/esp32/pcb-layout-design.html) ilustruje zależność strefy od konkretnej konstrukcji. Zachować rzeczywiste wielokąty i typy zakazów na każdej warstwie. Przy niejednoznacznym przypisaniu strefy do anteny zgłosić konieczność jawnego wskazania obszaru. Zachować dopuszczone wycięcia pod doprowadzenie RF. Ustalenie dotyczy podtestu radiowego. Niezależny DRC wykrył naruszenie.

### R4 · P2 · Bilans EIRP działa, ale samo ustawienie RBW nie wyznacza PSD

[Dane próby](repro.py#L227-L230) · [Wynik](wyniki.txt#L40-L41)

**Granica zakresu i niepełny przykład w dokumentacji.** [radio.rs, 12–19](../../../crates/domain/src/radio.rs#L12-L19) oraz [power.rs, 86–124](../../../crates/application/src/validate/radio_integration/power.rs#L86-L124) poprawnie stosują `EIRP[dBm] = P[dBm] + G[dBi] − L[dB]` dla jednego toru i informują o pominięciu gęstości widmowej oraz emisji niepożądanych. Próba R4 dla 17 dBm i strat 1 dB daje przy zysku 2 dBi wynik 18 dBm, a przy 5 dBi wynik 21 dBm. Program prawidłowo rozróżnia je względem limitu 20 dBm. W drugim przypadku podaje maksymalną moc nadajnika 16 dBm dla tej anteny.

**Gdzie kończy się to sprawdzenie.** [SpectrumLimits.md, 110](../../../docs/user-guide/tests/SpectrumLimits.md#L110) przedstawia limit PSD w postaci 10 dBm przy szerokości 1 MHz. [comparison.rs, 162–180](../../../crates/domain/src/spectrum/comparison.rs#L162-L180) porównuje dostępne punkty. Taki zapis wystarcza do porównania wyników PSD przygotowanych wcześniej zgodnie z metodą. Dla dwóch rozłącznych, już znormalizowanych części widma po 8 dBm w jednym oknie 1 MHz całkowita moc to `10 log₁₀(2·10^(8/10)) ≈ 11,01 dBm`. Ocena każdej części osobno ominęłaby przekroczenie. Sumowanie zwykłych próbek z nakładających się filtrów również byłoby błędem.

**Podstawa.** Norma [ETSI EN 300 328 V2.2.2, § 4.3.2.2 i 4.3.2.3](https://www.etsi.org/deliver/etsi_en/300300_300399/300328/02.02.02_60/en_300328v020202p.pdf#page=29) dla objętych nią urządzeń szerokopasmowych innych niż FHSS rozdziela średnią moc EIRP w trakcie transmisji pakietu i PSD w 1 MHz. Dla mocy obowiązuje 20 dBm z uwzględnieniem niższej deklaracji w opisanym przypadku urządzenia nieadaptacyjnego. Dla PSD jest to 10 dBm/MHz. [§ 5.4.3.2.1, s. 47–49](https://www.etsi.org/deliver/etsi_en/300300_300399/300328/02.02.02_60/en_300328v020202p.pdf#page=47) przewiduje m.in. następujące procedury pomiaru przewodzonego.

- Opcja 1 wymaga normalizacji do zmierzonej mocy EIRP, sumowania mocy liniowych w przesuwanym oknie 1 MHz i wyboru maksimum.
- Opcja 2 wymaga możliwości pracy ciągłej z wypełnieniem 100%. Po znalezieniu maksimum następuje pomiar m.in. z RBW 1 MHz, VBW 3 MHz, detektorem RMS i Max Hold. Dla aktywnych równocześnie torów trzeba uwzględnić ich łączną moc, zysk antenowy i ewentualny zysk kształtowania wiązki.

**Poprawka.** W przykładzie oznaczyć CSV jako gotowe wyniki właściwej procedury i wskazać wymagane metadane. W danych produktu rozróżnić moc jednego toru i moc łączną. W dowodach dla RED rozdzielić budżet EIRP, PSD, emisje niepożądane oraz pozostałe wymagania właściwe dla trybu pracy. Zestaw pozytywnych wyników obecnych funkcji nie zamyka samodzielnie art. 3 ust. 2 RED.

## Kontrole rachunkowe i interpretacja progów

| Co sprawdziłem | Wynik niezależnego rachunku i granice interpretacji | Kod i podstawa |
|---|---|---|
| dBm → dBµV | Przy 50 Ω i 0 dBm napięcie skuteczne to √(0,001 · 50) V. Poziom 106,9897 dBµV zgadza się z `90 + 10 log₁₀(R)`. Przy innym R stała 107 dB się zmienia. | [level.rs, 91–127](../../../crates/domain/src/spectrum/level.rs#L91-L127), [Rohde & Schwarz, RF Fundamentals, s. 37](https://cdn.rohde-schwarz.com/ymkt/na/content/RF_fundamentals_seminar_materials/1_RF_Fun_-_Introduction_to_Radio_Frequency_with_FFT_Windowing.pdf#page=37) |
| Detektory | Wstępny pomiar peak poniżej limitu quasi-peak jest użyteczny przy zgodnych filtrach, dostatecznym czasie obserwacji i tej samej emisji. Dla impulsów wynik quasi-peak zależy od częstości powtarzania. Sam wybór kolumny `quasiPeak` w uproszczonym `harmonic-limits` nie odtwarza detektora z wartości RMS. | [mod.rs, 42–52](../../../crates/domain/src/spectrum/mod.rs#L42-L52), [harmonic_limits.rs, 129–136](../../../crates/application/src/validate/emc/harmonic_limits.rs#L129-L136), [Keysight, Making EMI Compliance Measurements, s. 20–21](https://www.keysight.com/us/en/assets/7018-02883/application-notes/5990-7420.pdf#page=21) |
| Długość ścieżki zegarowej | Dla 100 MHz i εr = 4,4 kryterium λ/20 przy piątej harmonicznej daje 14,29 mm. Przy czasie narastania 1 ns warunek czasu przejścia w obie strony daje 71,46 mm. Program wybiera mniejsze ograniczenie. Uzasadniona jest kontrola obu wielkości. Piąta harmoniczna pozostaje założeniem, bo poziom wyższych harmonicznych zależy od zboczy. | [clock_routing.rs, 322–347](../../../crates/application/src/validate/emc/clock_routing.rs#L322-L347), [TI SCAA082A, s. 2–3, rys. 2](https://www.ti.com/lit/an/scaa082a/scaa082a.pdf#page=2) |
| Pętla przetwornicy | Dla założonego 6 nH i zmiany 2 A w 5 ns otrzymujemy `L · ΔI/Δt = 2,4 V`. Konwersja jest poprawna. Długość 6 mm sama nie przesądza o 6 nH, bo znaczenie ma przebieg powrotu i geometria całej pętli. | [converter_loop.rs, 30–45](../../../crates/application/src/validate/emc/converter_loop.rs#L30-L45), [Analog Devices AN-136, rys. 2–3](https://www.analog.com/en/resources/app-notes/an-136.html) |
| RMS i energia | Dla przebiegu liniowego od a do b średnia kwadratu na odcinku wynosi `(a² + ab + b²)/3`. Rozwinięcie iloczynu liniowych u oraz i i całkowanie po kroku Δt daje `Δt · (2u₀i₀ + u₀i₁ + u₁i₀ + 2u₁i₁)/6`. Oba wzory w kodzie są dokładne przy tej interpolacji. Energia ma znak, więc dla elementu magazynującego energię wynik netto może być bliski zeru. | [transient.rs, 97–110](../../../crates/domain/src/circuit/transient.rs#L97-L110), [transient.rs, 294–309](../../../crates/domain/src/circuit/transient.rs#L294-L309), [definicja energii w API](../../../docs/user-guide/scripting-api/Transient.md#L45-L47) i [OpenStax, University Physics II, § 9.5, energia i moc](https://openstax.org/books/university-physics-volume-2/pages/9-5-electrical-energy-and-power) |

## Odtworzenie i zakres testów

Uruchomiłem 1574 testy biblioteczne i 14 integracyjnych z pozytywnym wynikiem. W pakiecie bibliotecznym pozostaje pominięty podgląd `geometry::distance::tests::preview`. Wskazane testy integracyjne oznaczone `ignored` uruchomiłem osobno lub z `--include-ignored`. To wybrane zestawy z repozytorium. Kontrprzykłady z przeglądu są dodatkowe i wyjaśniają, dlaczego komplet pozytywnych wyników w tych zestawach nie wyklucza opisanych problemów.

Polecenia można wykonać z katalogu głównego repozytorium na badanej wersji z dołączonym skryptem. W moim uruchomieniu użyłem tymczasowego katalogu kompilacji Cargo. W przykładzie obowiązuje domyślny `target`.

```bash
cargo build --locked -p pcbcraft --bin pcbcraft
python3 context/reviews/2026-12-31-007-emc-red/repro.py target/debug/pcbcraft

cargo test --locked -p pcbcraft-application -p pcbcraft-domain --lib
cargo test --locked -p pcbcraft --test spectrum --test evidence
cargo test --locked -p pcbcraft --test evidence -- --ignored
cargo test --locked -p pcbcraft --test simulation -- --include-ignored
cargo test --locked -p pcbcraft --test fixture_board radio
cargo test --locked -p pcbcraft --test fixture_board antenna
cargo test --locked -p pcbcraft --test fields elmer_tests_a_pair -- --ignored
```

- Użyłem Rust 1.101.0, Pythona 3 z biblioteką standardową, KiCad CLI 10.0.9, ngspice 47 i ElmerSolver dla L7. Programy zewnętrzne powinny być dostępne w `PATH`. Wersje solverów mogą wpływać na ostatnie cyfry.
- [Skrypt](repro.py) używa `tests single-run`, API skryptowego i, dla R3, również `kicad-cli pcb drc`. Tworzy pliki w katalogach tymczasowych, korzystając z [projektów testowych CLI](../../../crates/cli/tests/fixtures). Minimalne płytki celowo izolują pojedynczy warunek. Przy R3 z raportu DRC wybieram wyłącznie naruszenia `items_not_allowed` dotyczące CLK.
- [Wyniki](wyniki.txt) zawierają 50 obserwacji podtestów, 14 pomiarów przebiegów przy dwóch krokach i 2 kontrole KiCada. `failed` może być prawidłowym wykryciem celowo wprowadzonego problemu. Dwa kolejne uruchomienia dały identyczne pliki wynikowe. Skrypt wypisuje obserwacje bez wymuszania zachowania bieżącej wersji. C5, C6 oraz część R4 o PSD wynikają z porównania metod i dokumentacji. W R1 i R2 obliczenia poza zakresem programu są jawnie opisanymi scenariuszami.
- Kryterium sukcesu poprawek to zgodność z wynikami kontrolnymi w odpowiednich punktach. W szczególności zachować rozstrzygnięcie po równoważnym zapisie geometrii i zmianie oznaczeń, wymagać danych wystarczających do oceny oraz pozostawiać otwarty zakres, którego model nie obejmuje.
