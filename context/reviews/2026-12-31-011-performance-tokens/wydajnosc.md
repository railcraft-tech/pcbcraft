# Gdzie pcbcraft zużywa czas i pamięć

[Wnioski](README.md) · [Koszt dla agenta](tokeny.md) · [Metoda i ograniczenia](metoda.md)

Wersja `release`. „Jetson” oznacza projekt demonstracyjny KiCada `jetson-agx-thor-baseboard` z plikiem PCB o rozmiarze 84 806 775 B. W tabelach z powtórzeniami podaję mediany. W szczególności oddzielam czas zewnętrznego wywołania MCP od czasu wywołań funkcji Rust w osobnym procesie.

<a id="w1"></a>
## W1 · P1 · Dodatkowa informacja o indukcyjności dominuje w czasie testu pętli przetwornic

[Oryginalny serwer](wyniki/emc-mcp.tsv#L1-L3) · [Eksperyment diagnostyczny](emc.py#L97-L132) · [Porównanie](wyniki/comparison.tsv) · [Ślad okien](wyniki/windows.tsv)

Na Jetsonie `tests_single_run` z `EMCValidator`, `format="json"` i jedynie `pair-impedance` wyłączonym względem konfiguracji domyślnej trwało **148,83 s**. Proces osiągnął 4,90 GiB pamięci rezydentnej. Raport miał 290 KiB i przekroczył limit odpowiedzi. Po tym czasie agent otrzymał 139 tokenów z odmową. Zmniejszenie samego kosztu obliczeń nie rozwiąże [problemu dostarczenia raportu](tokeny.md#t2).

W drugim wywołaniu MCP w tej samej sesji dodatkowo wyłączyłem `converter-loop`. Po 6,70 s serwer ponownie odmówił odpowiedzi, tym razem przy 289 KiB. Zmieniły się zarówno zakres pracy, jak i stan pamięci podręcznej.

Żeby ustalić koszt samego oszacowania, uruchomiłem w dwóch świeżych procesach CLI wyłącznie kontrolę `converter-loop`. W tym celu zbudowałem kopię z [licznikami i przełącznikiem jednego wywołania](emc.py#L20-L49). Każdy wariant wykonałem raz.

| Wariant kopii | Czas rzeczywisty | Czas CPU w przestrzeni użytkownika | Szczyt RSS | Kod |
|---|---:|---:|---:|---:|
| Pominięte `copper.nh` | 3,741 s | 3,143 s | 1,40 GiB | 0 |
| Z `copper.nh` | 107,758 s | 172,072 s | 4,96 GiB | 0 |

Po usunięciu z drugiego JSON **wyłącznie ośmiu dopisków z oszacowaniem w nH** pełne struktury były równe. [Kod oceny](../../../crates/application/src/validate/emc/converter_loop.rs#L378-L401) najpierw oblicza wartość na potrzeby opisu, potem sprawdza długość i obecność małego kondensatora w pobliżu. [Obliczenie nH](../../../crates/application/src/validate/emc/converter_loop.rs#L472-L486) nie wchodzi do tego kryterium. Wartość diagnostyczna oszacowania pozostaje istotna dla osób, które z niego korzystają.

**Skąd koszt.** [Poszukiwanie drogi](../../../crates/application/src/field/inductance.rs#L397-L452) buduje sieć ponownie wraz z poszerzaniem okna. Droga może już istnieć, a obliczenia są kontynuowane ze względu na warunki zbieżności, odległości i pokrycia płytki. Dla U75 uzyskano drogę we wszystkich sześciu krokach.

| Margines okna [mm] | Fragmenty przewodnika P | Pętle L | Czas kroku [s] |
|---:|---:|---:|---:|
| 6 | 1 283 | 596 | 1,935 |
| 12 | 1 550 | 683 | 2,196 |
| 24 | 3 225 | 1 546 | 4,276 |
| 48 | 7 293 | 3 501 | 10,657 |
| 96 | 15 764 | 7 178 | 38,960 |
| 192 | 16 731 | 7 529 | 45,333 |

[Macierz indukcyjności](../../../crates/domain/src/field/inductance/circuit.rs#L56-L71) zajmuje `8 × P²` bajtów, czyli 2,09 GiB dla ostatniego okna. [Wektory strumienia i tabela pętli](../../../crates/domain/src/field/inductance/circuit.rs#L124-L157) dodają m.in. `8 × P × L` bajtów, tu 0,94 GiB. [Kopiowanie tabeli](../../../crates/domain/src/field/inductance/circuit.rs#L163-L180) poprzedza [rozkład Cholesky’ego](../../../crates/domain/src/field/inductance/circuit.rs#L214-L229) o koszcie rzędu L³. [Niezależne przetwornice są liczone współbieżnie](../../../crates/application/src/validate/emc/converter_loop.rs#L58-L75). Ich czasy mogą na siebie zachodzić.

**Propozycja.** Rozdzielić ocenę kryterium od jawnie wybieranej diagnostyki nH. Pokazywać, kiedy oszacowanie pominięto i jak je uzyskać. W ścieżce pełnej oszacować rozmiar macierzy przed alokacją, ograniczyć współbieżność według dostępnej pamięci i sprawdzać anulowanie między rozszerzeniami. Dzisiaj [obsługa anulowania MCP](../../../crates/cli/src/commands/mcp.rs#L82-L98) może już odpowiedzieć klientowi, podczas gdy kod poza interpreterem kończy pracę. Samo znalezienie pierwszej drogi nie zapewnia zbieżności wartości nH.

**Sprawdzenie.** Porównać obie ścieżki dla kontroli z wynikiem pozytywnym, ostrzeżeniem, brakiem kondensatora i brakiem trasy. W pełnym trybie porównać także wartości nH i przypadki wymagające rozszerzania okna. W krótkim sprawdzić brak wejść do solvera i zgodność werdyktów, progów, jednostek oraz obsługi baseline. Szczególnej uwagi wymaga ostrzeżenie zawierające nH, bo [baseline rozpoznaje ustalenie po tekście](../../../crates/application/src/validate/baseline.rs#L17-L21). Przełączenie widoku mogłoby wtedy oznaczyć znany problem jako nowy. Osobno zasymulować brak pamięci w przyjętym budżecie i anulowanie żądania.

<a id="w2"></a>
## W2 · P2 · Podtest zgłoszony jako pominięty może wykonać pełną analizę

[Ustawienia i asercje](emc.py#L56-L75) · [Pomiary](wyniki/emc-mcp.tsv#L4-L6)

W nowym procesie ustawiłem `tests.skipped: [EMCValidator.return-path]`. Po rozgrzaniu serwera porównałem dwie konfiguracje. W obu otrzymałem 18 pominiętych kontroli, puste `findings` i 627 tokenów.

| Kontrole w specyfikacji EMC | Mediana trzech wywołań |
|---|---:|
| Wszystkie mają `enabled: false` | 278 ms |
| Tylko `return-path` włączony, pominięty przez konfigurację projektu | 3 023 ms |

[Harmonogram](../../../crates/application/src/validate/scheduler.rs#L234-L269) wywołuje `validator.run` przed dopasowaniem pominięć do etykiet zadań. [EMC sprawdza `enabled`](../../../crates/application/src/validate/emc/mod.rs#L260-L287), wykonuje m.in. [`return-path`](../../../crates/application/src/validate/emc/mod.rs#L130-L134) i [zwraca gotowe wiersze jako zadania](../../../crates/application/src/validate/emc/mod.rs#L377-L395). Na tym etapie już poniósł koszt [sprawdzenia przelotek](../../../crates/application/src/validate/emc/return_path.rs#L59-L102) i potencjalnie [kopii płytki do szukania poprawek](../../../crates/application/src/validate/emc/return_path.rs#L256-L266). Zadania odroczone przez `Answer::Later` mogą uniknąć pracy wewnątrz `job.run`. Zachowanie zależy od walidatora.

**Propozycja i test.** Rozpoznać statycznie znane etykiety wcześniej lub przenieść kosztowną część do funkcji zadania. Zachować kontrolę poprawności specyfikacji, liczenie pominięć, wykrywanie niepasujących nazw, kolejność i zasady baseline. W teście z licznikiem wywołań oczekiwać zera wejść do `return_path::run` przy pominięciu i jednego po jego usunięciu. Sprawdzić również zwykły błąd ustawień i odroczony podtest.

<a id="w3"></a>
## W3 · P1 · Wyznaczanie połączeń rośnie kwadratowo już na prostej ścieżce

[Pomiar funkcji](wyniki/phases.tsv#L2-L6) · [Generator ścieżki](phases.rs#L26-L60) · [Dwie rzeczywiste sieci](wyniki/phases.tsv#L17-L21) · [Wyniki MCP](wyniki/runs.tsv#L54-L57)

[`net_dump`](../../../crates/cli/src/commands/net.rs#L18-L36) za każdym razem [wyznacza połączenia z miedzi](../../../crates/application/src/net/dump.rs#L22-L28). Na Jetsonie wielkość sieci zmienia czas odpowiedzi o rząd wielkości mimo gotowej pamięci podręcznej.

| Sieć | Piny | Odcinki i łuki | Przelotki | Połączenia wyniku | `direct_connections` | `net_dump` MCP |
|---|---:|---:|---:|---:|---:|---:|
| `/CSI/CAM0.CSI2_CLK+` | 2 | 111 | 2 | 1 | 0,758 ms | 144,5 ms |
| GND | 1 229 | 1 125 | 1 405 | 261 | 2 675,9 ms | 2 425,2 ms |

Czasy funkcji i MCP pochodzą z niezależnych serii. Rozrzut na GND widać w surowych próbach. Do oceny złożoności służy dodatkowo syntetyczna sieć `SIG`. Ma stałą długość 100 mm, jedną warstwę, dwa pady określone przez ich środki, zero przelotek i zawsze jedno zwrócone połączenie. Zmieniałem tylko liczbę odcinków.

| Odcinki | 500 | 1 000 | 2 000 | 4 000 | 8 000 |
|---|---:|---:|---:|---:|---:|
| Mediana [ms] | 3,233 | 12,330 | 48,942 | 192,770 | 768,393 |

Podwojenie liczby odcinków kosztuje od 3,8 do 4,0 razy więcej czasu. [Budowa grafu](../../../crates/domain/src/net/direct.rs#L149-L232) przegląda dla każdego węzła przelotki, a dla każdego prostego odcinka wszystkie węzły i pady. [Przypięcie padów](../../../crates/domain/src/net/direct.rs#L18-L42) również sprawdza każdy węzeł. W próbie `SIG` wystarcza już składnik odcinki × węzły.

**Propozycja i test.** Na każdej warstwie danej sieci wyszukiwać kandydatów indeksem przestrzennym. Uwzględnić zasięg miedzi i tolerancję `JOIN_MM`, zostawić dokładne sprawdzenie geometrii oraz sortowanie punktów wzdłuż ścieżki. Porównać całe zbiory par z dotychczasowym algorytmem, w tym dla rozgałęzienia T, łuku, styku z pierścieniem przelotki, powtórzonego numeru padu, przecięcia obrysu poza środkiem i trzeciego padu przerywającego połączenie bezpośrednie. Powtórzyć serię `SIG` wraz z pomiarem pamięci indeksu.

<a id="w4"></a>
## W4 · P2 · Trafienie w cache netlisty wciąż czyta ponad 100 MiB

[Wyniki serwera](wyniki/runs.tsv#L54-L59) · [Pomiar funkcji](wyniki/phases.tsv#L17)

Pierwszy `net_dump` dla małej sieci Jetsona trwał 3,46 s. Kolejne zajmowały ok. 145 ms, choć sam algorytm połączeń potrzebował mniej niż 1 ms. Przy 168 B głównego wyniku serwer odczytał 107 504 139 B według `rchar`, czyli 102,5 MiB. `NetNames` w JSON miał niemal identyczny odczyt. W osobnej próbie `load_graph` na gotowym pliku cache trwał 152 ms. Wartości `rchar` uwzględniają również odczyty z pamięci operacyjnej.

[Przed odczytaniem cache](../../../crates/kicad/src/net/load.rs#L27-L51) program [czyta i analizuje hierarchię arkuszy oraz liczy skróty plików](../../../crates/kicad/src/net/load.rs#L112-L136), w tym całej płytki. [`NetCache::load`](../../../crates/kicad/src/net/cache.rs#L43-L57) dekoduje rekord i odtwarza sieci. [Adapter dla testów](../../../crates/kicad/src/fabrication.rs#L277-L282) odwołuje się do tej samej funkcji.

**Propozycja i test.** W pierwszej kolejności współdzielić niemodyfikowany graf w ramach jednego przebiegu testów. W sesji MCP można zapamiętywać również zestaw zależności i weryfikować zmiany przed powtórnym użyciem. Bazowy graf musi pozostać niezależny od `use_direct_links`, które zmienia wybraną sieć. Test powinien obejmować dwa zapytania bez zmiany, modyfikację zagnieżdżonego arkusza, dodanie i usunięcie arkusza, zmianę projektu, płytki, wariantu i wersji cache. Sprawdzić wyniki, liczbę odczytów i brak przeniesienia połączeń do innych zapytań.

<a id="w5"></a>
## W5 · P1 · Skrypty wielokrotnie przeszukują całą geometrię

[Warianty skryptów](repro.py#L29-L43) · [Podmiana w kopii i porównanie](repro.py#L253-L269) · [Czasy i rozmiary](wyniki/runs.tsv#L67-L73) · [Asercje](wyniki/checks.txt#L5-L7)

[`Board.shapes`](../../../crates/cli/src/script/board.rs#L522-L543) przy każdym wywołaniu [sprawdza nazwy i przechodzi po wszystkich kształtach](../../../crates/application/src/geometry/shapes.rs#L30-L83). Przy filtrze sieci [sprawdzenie nazwy](../../../crates/application/src/geometry/dump.rs#L97-L110) dodatkowo buduje wektor nazw z kształtów. Przy N zapytaniach o pojedyncze sieci i S kształtach daje to pracę rzędu N × S. Ten sam wzorzec występuje w [dostarczanym skrypcie `cap-loops.rhai`](../../../dist/.skills/pcbcraft/scripts/cap-loops.rhai#L59-L71), który pobiera pady oddzielnie dla kolejnych kondensatorów.

| Zadanie na Jetsonie | Oddzielne filtry | Jednorazowe grupowanie | Przyspieszenie | Tokeny odpowiedzi w obu wersjach |
|---|---:|---:|---:|---:|
| Liczby ścieżek według sieci | 5 103 ms | 118 ms | 43,1× | 18 165 |
| `cap-loops` dla U7 | 1 925 ms | 171 ms | 11,3× | 319 |
| `cap-loops` dla U65 | 2 027 ms | 240 ms | 8,4× | 856 |

W pierwszej próbie wynik obejmuje też sieci bez ścieżek. Wspólna mapa zawiera 1 387 sieci i 22 151 kształtów typu `track`. W kolejnych dwóch próbach zmieniłem w kopii sposób zebrania padów z warstw zewnętrznych. Dla każdej pary porównałem bajt po bajcie tekst głównego wyniku. Zysk czasu nie zmniejszył liczby tokenów. Do pracy agenta można jeszcze zawęzić zwracany zbiór do interesujących go sieci.

**Propozycja i test.** Najpierw zmienić przykład w dystrybucji i pokazać grupowanie w instrukcji skryptowej. Następnie sprawdzić leniwy indeks identyfikatorów kształtów według sieci, oznaczenia elementu i źródła. Zachować kolejność z płytki, rozróżnienie nieznanej nazwy od pustego wyniku, powtarzające się numery padów i działanie filtrów łączonych z oknem. Porównać serię zapytań i pamięć z kosztem pojedynczego filtra na małej płytce. Dla jednego elementu budowa całego indeksu może być droższa od skanu.

<a id="w6"></a>
## W6 · P2 · Odrzucony zrzut geometrii zajmuje setki MiB przed sprawdzeniem limitu

[Wywołania MCP](wyniki/runs.tsv#L25-L31) · [Koszty faz Rust](wyniki/phases.tsv#L22-L25) · [Kod pomiaru](phases.rs#L105-L122)

Na CM5 Minima pełny `geometry_dump` zwrócił odmowę przy 10 384 KiB. Pierwsze takie zapytanie po małych oknach trwało 494 ms, kolejne 291 ms. Szczyt RSS procesu wzrósł z 35 472 do 435 388 KiB, a po obsłużeniu żądania RSS wynosił 355 108 KiB. Sam plik PCB ma 3 382 011 B. Jest to obserwacja pamięci procesu, z której nie można wnioskować o wycieku.

| Osobna próba na gotowej geometrii | Mediana, 5 prób | Długość tekstu bez końcowego LF |
|---|---:|---:|
| `dump_json` i zwolnienie drzewa wartości | 192,7 ms | — |
| Formatowanie z wcięciami i zwolnienie tekstu | 70,9 ms | 35 746 024 B |
| Zapis zwarty i zwolnienie tekstu | 29,5 ms | 10 633 822 B |

[`dump_json`](../../../crates/application/src/geometry/dump.rs#L113-L134) tworzy [drzewo wartości z geometrią warstw](../../../crates/application/src/geometry/dump.rs#L172-L186), łącznie z [opisami obrysów](../../../crates/application/src/geometry/dump.rs#L203-L268). [`Product::json`](../../../crates/cli/src/commands/output.rs#L493-L512) przygotowuje z góry oba teksty. [`Outcome::serialized`](../../../crates/cli/src/commands/output.rs#L317-L330) podobnie tworzy teksty i drzewo, aby zachować kolejność pól struktury. Tymczasem [Rhai](../../../crates/cli/src/script/convert.rs#L20-L28) bierze z `Product::Data` tylko wartość, a [MCP](../../../crates/cli/src/commands/output.rs#L399-L427) wybiera potrzebny tekst i dopiero na końcu sprawdza jego długość.

**Propozycja i test.** Najpierw przygotowywać wyłącznie format potrzebny odbiorcy. Dla dużych zrzutów MCP serializować elementy do bufora z limitem i przerwać po przekroczeniu budżetu. Zwrócić informację o przekroczeniu z obsługiwaną alternatywą, bez fragmentu uszkodzonego JSON. Dla pliku można pisać strumieniowo. Samo opóźnienie formatowania pozostawia koszt drzewa wartości. W świeżych procesach porównać HWM i czasy dla małego okna, pełnego zrzutu, celu plikowego i skryptu pobierającego jedno pole. Zweryfikować kolejność pól, precyzję liczb, kompletność pliku i zachowanie [jawnego `inline`](tokeny.md#t3).

<a id="w7"></a>
## W7 · P2 · Pierwsze odczyty różnych widoków wielokrotnie parsują tę samą płytkę

[Porównanie serwerów](wyniki/runs.tsv#L2-L41) · [Rozmiary plików i czasy CLI](wyniki/boards.tsv) · [Pomiary funkcji](wyniki/phases.tsv#L7-L16)

Warto zachować długotrwałą sesję MCP. Przy kolejnych wywołaniach na tych samych plikach pamięć podręczna w procesie daje wyraźny zysk. Poniżej czas `board_summary` w ms. Pierwsze dwie kolumny to po jednym wywołaniu, ostatnia to mediana pięciu powtórzeń w pierwszym procesie.

| Projekt | Nowy proces bez cache | Nowy proces z plikiem `.bin` | Ten sam proces |
|---|---:|---:|---:|
| two-resistors | 1,26 | 1,01 | 0,16 |
| StickHub | 25,19 | 6,05 | 0,73 |
| CM5 Minima | 71,74 | 13,91 | 1,13 |
| video | 129,18 | 24,60 | 3,00 |
| Jetson, czas do odmowy | 1 998,52 | 207,05 | 14,80 |

Na Jetsonie pierwszy odczyt osiągnął 1 406 524 KiB szczytu RSS i 169 666 421 B odczytów procesu. W nowym serwerze z gotowym plikiem cache szczyt wyniósł 408 952 KiB. [`load_cached`](../../../crates/kicad/src/geometry/cache.rs#L41-L86) przy braku wpisu [czyta bajty do obliczenia skrótu](../../../crates/kicad/src/geometry/cache.rs#L214-L219), potem czyta tekst do parsowania. W osobnej próbie samo `load_cached` z pliku trwało 143 ms, powtórzenie z pamięci 0,058 ms.

[Adapter `BoardSource`](../../../crates/kicad/src/fabrication.rs#L210-L241) ma oddzielne pamięci podręczne. Po wcześniejszym załadowaniu geometrii z `.bin` pierwsze odczyty w tym samym procesie kosztowały kolejno 1 433 ms dla `load`, 580 ms dla `facts`, 935 ms dla `footprints` i 617 ms dla `tracks`. Powtórki trwały po ok. 0,003 ms. [Geometria](../../../crates/kicad/src/geometry/mod.rs#L45-L48), [dane płytki](../../../crates/kicad/src/geometry/facts.rs#L11-L13), [footprinty](../../../crates/kicad/src/geometry/footprints.rs#L19-L21) i [ścieżki](../../../crates/kicad/src/geometry/mod.rs#L115-L120) osobno wywołują `board_sexp`. [Walidator EMC](../../../crates/application/src/validate/emc/mod.rs#L341-L350) pobiera trzy pierwsze widoki.

**Propozycja i test.** Obliczać skrót i parsować ten sam odczytany bufor, gdy cache wymaga odbudowy. W zadaniach wymagających kilku widoków przeanalizować plik raz, zbudować potrzebne reprezentacje i zwolnić drzewo parsera. Zachować leniwy odczyt przy pojedynczym widoku. Geometria po nałożeniu reguł odstępów i surowy `BoardSource::load` mają różną semantykę. Sprawdzić zgodność obu przy zmianie `.kicad_pcb`, `.kicad_pro` i `.kicad_dru`, pracę bez zapisu cache oraz pamięć szczytową. Mierzyć też pierwsze wywołanie po zmianie projektu, bo to częsty przypadek podczas iteracji agenta.
