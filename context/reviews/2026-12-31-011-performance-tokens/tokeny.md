# Ile kontekstu zajmuje praca z pcbcraft

[Wnioski](README.md) · [Czas i pamięć](wydajnosc.md) · [Metoda i ograniczenia](metoda.md) · [Surowe wyniki MCP](wyniki/runs.tsv)

Używam `o200k_base`. O ile nie zaznaczam inaczej, liczę oba bloki tekstowe odpowiedzi MCP. Osobno mierzę argumenty, schematy narzędzi i dokumentację. **Odmowa** oznacza, że agent dostaje błąd i musi zmienić zapytanie. Nie doliczam mu treści, której serwer nie wysłał.

<a id="t1"></a>
## T1 · P1 · Pierwsze zalecane zapytanie zwraca cały spis płytki

[Instrukcja MCP](../../../docs/MCP.md#L13) · [Skill pcbcraft](../../../dist/.skills/pcbcraft/SKILL.md#L109) · [Definicja narzędzia](../../../crates/cli/src/commands/mod.rs#L116-L125) · [Próba](repro.py#L207-L250)

Wszystkie trzy miejsca kierują agenta najpierw do `board_summary`. [Implementacja](../../../crates/application/src/geometry/summary.rs#L15-L87) wylicza szczegóły wszystkich footprintów i sieci z padami. [Argumenty](../../../crates/cli/src/commands/geometry.rs#L422-L445) pozwalają wybrać pliki. Narzędzie nie przyjmuje `window`, `net` ani `output`, które pojawiają się w [ogólnym komunikacie o limicie](../../../crates/cli/src/commands/output.rs#L416-L427).

| Projekt | Footprinty / sieci | MCP `board_summary` | CLI `board summary` | MCP obrys, warstwy i liczebności |
|---|---:|---:|---:|---:|
| two-resistors | 3 / 2 | 396 | 577 | 70 |
| StickHub | 94 / 47 | 8 599 | 13 485 | 71 |
| CM5 Minima | 112 / 220 | 13 331 | 20 476 | 95 |
| video | 189 / 588 | 29 157 | 44 666 | 80 |
| Jetson AGX Thor | 1 125 / 1 387 | odmowa przy 323 KiB | 200 517 | 121 |

[CLI i liczebności](wyniki/boards.tsv) · [MCP](wyniki/runs.tsv#L2-L41)

Na Jetsonie po 2 s agent dostaje 98 tokenów komunikatu. Obejście przez odczyt całego `stdout` CLI to 542 736 B. Do ustalenia rozmiaru zadania wystarczą cztery pola. Ostatnia kolumna to rzeczywisty wynik tego skryptu Rhai, sprawdzony z CLI na wszystkich pięciu projektach.

```rhai
let b=board(); [b.outline,b.layers,b.parts.len,b.nets.len]
```

Parametry `script_run` zajęły 35 tokenów wobec 13 dla `board_summary`. Przy znanej nazwie można od razu użyć `geometry_find_symbol` albo `board_rules`. Na wszystkich czterech większych płytkach odpowiedź o regułach GND zajęła 247–471 tokenów. Skrypt nie podaje nazw elementów ani sieci. Przy ich wyszukiwaniu trzeba wybrać dalsze pola. Oszczędność dotyczy kontekstu. [Odczyt właściwości obiektu Board](../../../crates/cli/src/script/board.rs#L497-L503) i tak tworzy całe podsumowanie przy pierwszym odczycie, zapamiętuje je i klonuje żądane pole. Na `video` było to 4,93 ms wobec 3,00 ms bezpośrednio w MCP przy rozgrzanej pamięci podręcznej.

**Propozycja.** Dodać jawny krótki widok z obrysem, warstwami, liczebnościami i metadanymi pliku. Zaimplementować go bez budowy pełnych tablic JSON. Dla wyszukiwania nazw przydadzą się filtr, stronicowanie i wskazanie następnej strony. Zmienić zalecenie w trzech źródłach razem i kierować komunikat odmowy do obsługiwanych parametrów. Zachować obecny pełny widok dla jego odbiorców.

**Sprawdzenie.** Na pięciu wejściach porównać obrys, warstwy, sumy, `board`, `savedSecondsAgo` i `openInKicad` z pełnym widokiem. Jako cel dla krótkiej odpowiedzi proponuję 500 tokenów z uwagami w tej próbie. Po złączeniu stron oczekiwać tych samych nazw w tej samej kolejności, bez powtórzeń i luk. Zmiana płytki między stronami powinna unieważniać kontynuację.

<a id="t2"></a>
## T2 · P1 · Brak nowych ustaleń kosztuje 26 tys. tokenów, a większy raport przepada

[Próba i asercje](repro.py#L287-L317) · [Czasy, tokeny, odmowy](wyniki/runs.tsv#L58-L66) · [Liczebności](wyniki/checks.txt#L2-L4)

| Zadanie na Jetsonie | `human` | `json` | Wybrane pola przez Rhai |
|---|---:|---:|---:|
| `NetNames`, 883 testy, 168 niezaliczonych | 18 704 | 34 258 | 237 |
| `NetNames` po zapisaniu stanu odniesienia, bez zmian | — | 26 221 | 123 |
| `RoutingAngles`, 149 testów, 1 465 ustaleń | 47 391 | odmowa przy 443 KiB | 318 |

[Porównanie z baseline](../../../crates/application/src/validate/baseline.rs#L124-L155) usuwa znane ustalenia, ale [raport](../../../crates/application/src/validate/report.rs#L114-L178) zawiera też wiersze poszczególnych testów. W drugim wierszu tabeli `tests` zawiera 883 wpisy, a `findings` jest puste. Wszystkie 168 problemów było już znanych. Żaden nie zniknął i nie pojawił się żaden nowy. Porównałem `ok`, `summary`, `baseline`, `findings`, `broken` i `missing` z oryginałem. Zgodność wszystkich tych pól wystarczyła do oceny zmiany. Oba wywołania trwały podobnie długo, odpowiednio 147 i 149 ms.

W pierwszym i trzecim wierszu skrypt zachowuje pełny raport w pliku, oddaje stan, liczniki i najwyżej dwa błędy. W `RoutingAngles` trzy testy nie przeszły i 146 miało ostrzeżenia. Podgląd nie wystarcza do przejrzenia wszystkich ustaleń. Dla `NetNames` sprawdziłem zgodność całego zapisanego JSON z bezpośrednią odpowiedzią. Dla `RoutingAngles` sprawdziłem zgodność liczników i liczby ustaleń z plikiem.

```rhai
let r = tests_single_run(#{type_name:"RoutingAngles",
    spec:#{project:"jetson-agx-thor-baseboard.kicad_pro"}});
write_text("report.json", to_json(r));
#{ok:r.ok, summary:r.summary, all:r.findings.len,
  errors:r.findings.filter(|f| f.severity=="error").extract(0,2)}
```

Przykład zapisuje `report.json` w katalogu roboczym. W próbie był to katalog tymczasowy. W projekcie warto wybrać wolną ścieżkę, żeby uniknąć nadpisania pliku. **Trzeba sprawdzić `r.ok`**, gdyż poprawne wykonanie skryptu z wynikami negatywnymi zwraca sukces narzędzia. W obu przypadkach `r.ok` było fałszywe.

[`tests_run` i `tests_single_run`](../../../crates/cli/src/commands/mod.rs#L497-L558) nie mają celu plikowego dla pełnego JSON. `junit_xml` w pierwszym z nich pozostawia wyjście konsolowe. [Kod uruchamiający](../../../crates/cli/src/commands/tests_cmd.rs#L296-L326) przygotowuje też tekst konsoli, zanim [wybierze JSON](../../../crates/cli/src/commands/tests_cmd.rs#L360-L390). Odmowa po długim teście [EMC](wydajnosc.md#w1) jest szczególnie kosztowna, bo do odzyskania danych może być konieczne ponowne liczenie.

**Propozycja i test.** Zapewnić tryb podsumowania i zapis pełnego JSON podczas tego samego uruchomienia. Zwrócić kod, stan, podliczenia baseline, liczbę i próbkę ustaleń według ważności, liczbę pominiętych pozycji i ścieżkę. Zachować rozróżnienie między testem zaliczonym, pominiętym, bez wyniku i błędem konfiguracji. Testować identyczność kodu wyjścia, `isError` i pól z raportem pełnym dla każdego z tych stanów, także po zmianie baseline. Sprawdzić obsługę błędu zapisu i brak ponownego wykonania walidatora przy pobieraniu szczegółów.

<a id="t3"></a>
## T3 · P2 · Jawne `output="inline"` niemal podwaja koszt JSON z geometrią

[Próba](repro.py#L223-L230) · [Odpowiedzi](wyniki/runs.tsv#L26-L29) · [Kontrakt MCP](../../../docs/MCP.md#L7-L9)

| Okno na CM5 Minima | Bez `output`, bajty danych / tokeny odpowiedzi | `output="inline"`, bajty danych / tokeny odpowiedzi |
|---|---:|---:|
| `83-85x53-55` | 73 404 / 29 368 | 255 433 / 55 534 |
| `83-86x53-56` | 90 617 / 36 230 | odmowa przy 306 KiB |

W pierwszej parze sparsowane obiekty są równe. [Wybór celu](../../../crates/cli/src/commands/geometry.rs#L668-L694) kieruje `inline` do gałęzi plikowej z wcięciami. [Wysyłka przez MCP](../../../crates/cli/src/commands/output.rs#L44-L60) wybiera wariant zwarty dla `Product::Data`, a [dla pliku](../../../crates/cli/src/commands/output.rs#L122-L124) przepisuje gotowy tekst. Już 2 × 2 mm potrafi wypełnić znaczną część kontekstu. Do czasu poprawki w MCP warto pominąć `output` przy pobieraniu danych JSON i zaczynać od filtrów `net`, `layer` lub od wyniku konkretnej operacji.

**Propozycja i test.** Dla JSON zwracanego bezpośrednio przez MCP ujednolicić ścieżki. Oba warianty powinny zmieścić się w limicie na obu oknach i dać identyczny blok danych. Sprawdzić osobno zapis sformatowanego pliku, CLI, obrazy oraz zachowanie obiektów plikowych w Rhai.

<a id="t4"></a>
## T4 · P2 · Limit tekstu nie obejmuje drugiego bloku odpowiedzi

[Próba obciążeniowa](repro.py#L202-L204) · [Pomiar](wyniki/runs.tsv#L13)

`script_run` zwrócił `42` z końcem wiersza, czyli **3 B danych i 313 650 B uwag, razem 97 902 tokeny**. MCP uznał wywołanie za udane. To celowa próba graniczna z 2 100 porównaniami kolejnych liczb z tekstem. Nie estymuję na tej podstawie częstości takich błędów w projektach.

[Ostrzeżenie o typach](../../../crates/cli/src/script/compare.rs#L68-L86) zawiera bieżącą wartość. Zbiór powtórzeń rozpoznaje identyczne napisy, więc każdy kolejny przykład powiększa [bufor uwag](../../../crates/cli/src/script/mod.rs#L286-L296). [Limit 256 KiB](../../../crates/cli/src/commands/output.rs#L399-L427) obejmuje tylko `stdout`. [Serwer](../../../crates/cli/src/commands/mcp.rs#L109-L116) przesyła również `stderr`.

**Propozycja i test.** Grupować w trakcie powstawania uwag według przyczyny i miejsca w skrypcie. Pokazać kilka wartości i licznik reszty, zarezerwować miejsce na stan, błędy i ostrzeżenia o niezapisanej płytce. Sprawdzić łączny rozmiar bloków UTF-8 przy granicy, po jej przekroczeniu przez same uwagi i przez sumę dwóch mniejszych bloków. Pierwszy blok powinien pozostać poprawnym JSON, jeśli narzędzie zwraca JSON. Nawet przy wspólnym limicie bajtów przydaje się domyślny limit liczby rekordów, co ilustruje T3.

<a id="t5"></a>
## T5 · P2 · Odnośnik do jednej metody pobiera całą stronę API

[Zapytania i porównanie](repro.py#L186-L201) · [Odpowiedzi](wyniki/runs.tsv#L5-L12) · [Sekcje instrukcji](wyniki/tokens.tsv#L5-L20)

| Zapytanie `script_api` | Tokeny odpowiedzi |
|---|---:|
| Indeks | 1 686 |
| `Board` lub `Board.md#padreference-number` | 10 006 |
| `Board` z `format="json"` | 561 |
| `Draft` | 16 911 |
| `SchematicDraft` | 8 054 |
| `tools` | 19 847 |
| `geometry_check` | 421 |

[Parser odnośnika](../../../crates/cli/src/script/guide.rs#L93-L100) usuwa fragment po `#`. [Generator](../../../crates/cli/src/script/api.rs#L685-L730) zwraca stronę i listę sygnatur lub argumenty wszystkich narzędzi. W próbie oba teksty o `Board` są identyczne. Sama sekcja `.pad(...)` wycięta lokalnie zajmuje 43 tokeny. To rozmiar fragmentu dokumentacji. Wariant JSON dostarcza metadane, pełny tekst zawiera dodatkowe przykłady i objaśnienia.

[Instrukcja skryptowa](../../../dist/.skills/pcbcraft-scripting/SKILL.md#L22) zaleca jednorazowe poznanie indeksu. Pełne pliki `pcbcraft` i `pcbcraft-scripting` w `dist/.skills` mają 8 689 i 9 117 tokenów. Dla porównania sekcje `Geometry` i `Rules` zajmują 743 i 1 570. Nie każda sesja potrzebuje obu plików w całości. Samo wycięcie fragmentu może pominąć istotne warunki użycia.

**Propozycja i test.** Po indeksie odpytywać o nazwę potrzebnego narzędzia. W API obsłużyć wybór sekcji z odpowiednimi przeciążeniami i odnośnikiem do strony. Dodać testy dla `.pad`, `.pads`, nieznanej kotwicy, odnośnika do przewodnika i pełnej strony. W głównej instrukcji zachować reguły dotyczące stanu plików, skutków operacji i interpretacji wyników, a dłuższe przykłady ładować na żądanie.

<a id="t6"></a>
## T6 · P3 · Koszt katalogu zależy od sposobu wczytywania narzędzi przez klienta

[Próba lokalna](repro.py#L172-L185) · [Wyniki](wyniki/tokens.tsv#L1-L4)

[Serwer](../../../crates/cli/src/commands/mcp.rs#L42-L66) filtruje dostępność symulatorów i wysyła wszystkie dostępne definicje. W tej instalacji 52 schematy zajmują 80 410 B i 19 051 tokenów. [Rejestr](../../../crates/cli/src/commands/mod.rs#L90-L94) już korzysta z `OnceLock`. Wpływ rozmiaru katalogu na kontekst zależy od tego, które schematy klient przekazuje modelowi i jak je buforuje.

Dwie symulacje na odebranej tablicy `tools` pozwalają oszacować skalę możliwych zmian.

- Usunięcie tylko powtarzanego [opisu `cwd`](../../../crates/cli/src/commands/mod.rs#L1045-L1060) przy zachowaniu typu i wymagalności daje 18 167 tokenów, o 884 mniej. Serwer podaje tę informację również przy inicjalizacji. Część klientów może jej nie pokazać.
- Wybór `board_summary`, `board_rules`, `geometry_find_symbol`, `geometry_check`, `geometry_find_free`, `script_api` i `script_run` daje 2 450 tokenów. To przykładowy zestaw do geometrii o mniejszej funkcjonalności.

**Propozycja i test.** Najpierw zmierzyć, ile definicji konkretny klient udostępnia w rozmowie. Jeśli ładuje wszystko, sprawdzić wyszukiwanie narzędzi na żądanie albo opcjonalny profil serwera. Zachować pełny katalog domyślny. Przed skracaniem opisów sprawdzić liczbę błędnych wywołań, dobór narzędzi, bezwzględne `cwd` i dostęp do potrzebnych funkcji. Oba przekształcenia wykonano poza serwerem.

<a id="sesja"></a>
## Bilans jednego zadania agenta

[Próba C1–C10](repro.py#L272-L284) · [Wszystkie wywołania](wyniki/runs.tsv#L42-L53) · [Kontrola wyniku](wyniki/checks.txt#L1)

Na StickHubie zadaniem było zebranie oznaczenia, położenia i uporządkowanej listy sieci padów dla dziesięciu wskazanych kondensatorów. Oba warianty korzystały z rozgrzanego serwera. Wspólne przygotowanie przez `board_rules` pomijam w obu sumach.

| Sposób wykonania | Parametry | Odpowiedzi | Razem | Czas wywołań |
|---|---:|---:|---:|---:|
| 10 × `geometry_find_symbol` | 190 | 2 346 | 2 536 | 1,119 ms |
| 1 × `script_run` | 86 | 263 | 349 | 2,709 ms |
| `script_run` z doliczonym pierwszym pobraniem indeksu | 99 | 1 949 | 2 048 | — |

```rhai
let b=board(); let rows=[];
for r in ["C1","C2","C3","C4","C5","C6","C7","C8","C9","C10"] {
    let p=b.part(r);
    rows.push([r,p.at,p.pads.map(|x| x.net)]);
}
rows
```

Skrypt zwrócił dokładnie wymagane pola, pomijając pozostałe informacje o footprintach. Po poznaniu API to o 86% mniej tokenów na zadanie. Sam czas serwera był dłuższy o ok. 1,6 ms. Pomiar nie obejmuje czasu decyzji modelu. Po doliczeniu także całego pliku `pcbcraft-scripting` wyłącznie wariantowi skryptowemu jednorazowy narzut wyniósłby 10 816 tokenów z indeksem. Przy tych samych rozmiarach odpowiedzi koszt zwracałby się przy piątym takim zestawie. To scenariusz obliczeniowy, zależny od ponownego użycia instrukcji.

Wybór formatu ma znaczenie także bez skryptów. [`net_dump` dla GND](wyniki/runs.tsv#L56-L57) zajął 7 979 tokenów w formacie czytelnym dla człowieka i 41 565 w JSON, przy ok. 2,4 s w obu próbach. Do pobieżnego odczytu wystarczy czasem krótszy wariant. Do dalszych obliczeń warto zachować strukturę i zwrócić agentowi wynik operacji na danych. [Koszt samego wyznaczania połączeń](wydajnosc.md#w3) pozostaje do rozwiązania osobno.
