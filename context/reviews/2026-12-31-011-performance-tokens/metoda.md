# Jak odtworzyć pomiary

[Wnioski](README.md) · [Czas i pamięć](wydajnosc.md) · [Tokeny](tokeny.md)

Stan `c7b0c0fab67052bc12cbd52a3755e1a48080eed5` z 31 grudnia 2026. Linux x86-64, Ryzen 7 5700X, 8 rdzeni i 16 wątków, 31 GiB RAM. Projekty robocze leżały na tmpfs. [Wersje narzędzi, rozmiary i sumy kontrolne wejść](wyniki/environment.json) pozwalają odróżnić zmianę programu od zmiany danych.

## Odtworzenie

Potrzebne są Linux z `/proc`, Rust z Cargo, Python z `tiktoken`, `kicad-cli` oraz katalog demonstracyjny KiCada. W tym pomiarze KiCad miał wersję 10.0.9. Oba skrypty przyjmują `--demos KATALOG`. Kopiują pliki projektu do tymczasowych katalogów i tam zapisują pamięci podręczne, konfigurację prób i raporty. Nie wymagają otwarcia płytki w edytorze.

Skrypty odtwarzają pomiary wersji sprzed poprawek. Uruchom je w osobnym worktree commita wskazanego powyżej, kopiując cały katalog tego przeglądu do `context/reviews` w tym worktree. Poniższe polecenia zakładają katalog główny tego worktree i pobrane zależności Cargo z `Cargo.lock`. Pierwsze użycie `o200k_base` może wymagać pobrania słownika.

```bash
review=context/reviews/2026-12-31-011-performance-tokens
work=$(mktemp -d)
python3 -m venv "$work/venv"
"$work/venv/bin/python" -m pip install tiktoken==0.14.0
"$work/venv/bin/python" "$review/repro.py" "$work/wyniki"
```

[repro.py](repro.py) buduje lokalny `pcbcraft` przez `cargo build --release --locked --offline --bin pcbcraft`. Plik [phases.rs](phases.rs) kompiluje osobno przez `rustc -O` z bibliotekami z tego samego przebiegu Cargo. Wykonuje też próby przez CLI oraz rzeczywiste `initialize`, `tools/list` i `tools/call` po stdio. Asercje dotyczą tego commita, w tym oczekiwanych odmów. Po naprawie zmiana takiej asercji wymaga obejrzenia nowego wyniku.

**Dłuższa próba EMC** zużywa ok. 5 GiB RAM na proces, a budowa kopii dodatkowo potrzebuje miejsca na artefakty Cargo. Najpierw należy zbudować zwykłą wersję jak wyżej. Bez `--trace` wykonuje się tylko część MCP. Skrypt zakłada domyślną lokalizację `target/release/pcbcraft` dla wersji z repozytorium.

```bash
"$work/venv/bin/python" "$review/emc.py" "$work/wyniki" --trace
```

[emc.py](emc.py) oddziela pomiar niezmienionego programu przez MCP od próby diagnostycznej CLI. W drugim przypadku skrypt tworzy tymczasową kopię źródeł i buduje ją z licznikami. W tej kopii można pominąć jedno wywołanie `copper.nh`. W przeglądzie wykorzystałem wcześniej zbudowaną lokalną kopię z tymi samymi zmianami i sprawdziłem zgodność zmienionych plików z generatorem. Wyniki instrumentacji opisują ten eksperyment. W dystrybucji nie ma przełącznika `REVIEW_OMIT_NH`.

## Jak czytać wyniki

| Plik | Zawartość |
|---|---|
| [boards.tsv](wyniki/boards.tsv) | Liczba footprintów i sieci z padami na płytce, rozmiar `.bin` oraz trzy uruchomienia `pcbcraft board summary` jako nowych procesów CLI z gotowym plikiem cache |
| [runs.tsv](wyniki/runs.tsv) | Kolejne wywołania MCP, czasy, pamięć, bajty i tokeny. Wiersze grupują powtórzenia tego samego zapytania |
| [tokens.tsv](wyniki/tokens.tsv) | Katalog narzędzi, dwa eksperymenty ze schematami narzędzi, pełne pliki `SKILL.md` z `dist/.skills` i wybrane sekcje |
| [checks.txt](wyniki/checks.txt) | Porównania danych po skróceniu odpowiedzi i po zmianie sposobu iteracji |
| [phases.tsv](wyniki/phases.tsv) | Wywołania funkcji Rust z pominięciem klienta i transportu. Wiersze z `#` podają rozmiar zadania |
| [emc-mcp.tsv](wyniki/emc-mcp.tsv) | Oddzielna sesja z `EMCValidator` i porównanie `enabled` z `tests.skipped` |
| [comparison.tsv](wyniki/comparison.tsv) i [windows.tsv](wyniki/windows.tsv) | Czas i pamięć przy zmianie jednej gałęzi w kopii oraz rozmiar układu i czas każdego rozszerzenia obszaru obliczeń |

### Czas i pamięć

- `first` przy podsumowaniu rozpoczyna nową sesję bez `.pcbcraft`. `repeat` korzysta z tego samego procesu i niezmienionych plików. `disk` uruchamia nowy serwer z zapisanym `.bin`. Pamięć stron systemu pozostaje dostępna. `disk` mierzy więc dekodowanie i pozostałą pracę przy trafieniu na plik cache w tmpfs.
- `median_ms` to mediana `n` kolejnych prób, `samples_ms` zachowuje wszystkie wyniki w kolejności wykonania. `n=1` oznacza pojedynczą obserwację. Stoper MCP biegnie od zapisu gotowego żądania do odebrania całego wiersza odpowiedzi. Pomija zestawienie sesji, parsowanie odpowiedzi przez Pythona, tokenizację i czas modelu. CLI obejmuje start i koniec procesu. Pomiary w Rust obejmują zwolnienie zwróconej wartości. Nie należy dodawać wyników z różnych procesów jako dokładnego podziału jednego przebiegu.
- `rchar_B` pochodzi z różnicy `/proc/PID/io` serwera w pierwszej próbie, włącznie z wejściem stdio i innymi odczytami procesu. To licznik bajtów odczytanych przez proces, także z pamięci operacyjnej. `RSS_KiB` i `HWM_KiB` to odpowiednio bieżąca i szczytowa pamięć rezydentna całego serwera po ostatniej próbie w wierszu. Szczyt obejmuje poprzednie zapytania tej sesji. Pamięć zatrzymana przez alokator nie dowodzi wycieku.
- W porównaniu CLI dla EMC każda próba ma własny proces. `HWM_KiB` pochodzi z `wait4`. Czasy CPU obejmują wiele wątków. Okna różnych urządzeń z [windows.tsv](wyniki/windows.tsv) mogą liczyć się jednocześnie, więc ich suma przekracza czas użytkownika.

### Tokeny

- `blocks_B` rozdziela rozmiary bloków tekstowych znakiem `+`. `text_tok` sumuje `len(encode_ordinary(blok))` dla tych bloków z pierwszej próby, łącznie z uwagami o plikach. `params_tok` mierzy zwarty JSON obiektu `{name,arguments}` ze stałym `cwd="/work"`. Dla CLI liczę całe `stdout`. Parametry skryptów liczę w postaci wysłanej przez [repro.py](repro.py). W przykładach w raporcie dodałem podziały wierszy dla czytelności. Ścieżki tymczasowe, data zapisu, kolejność i tekst diagnostyki mogą zmienić wynik o kilka tokenów.
- `ok` oznacza powodzenie wywołania narzędzia. Skrypt może prawidłowo zwrócić negatywny wynik testu jako `ok:false` wewnątrz danych. `fail` oznacza tutaj odebrany raport z niezaliczonymi testami. `limit` oznacza odmowę. Wtedy `text_tok` jest kosztem komunikatu, a `refused_KiB` to rozmiar odrzuconego tekstu podany przez program, po zaokrągleniu w dół.
- `tools/list` liczę po ponownym zapisaniu samej tablicy `tools` w zwartym JSON. Lista zależy od dostępności symulatorów na danej maszynie. Klient może wyszukiwać narzędzia na żądanie, przekształcać ich opisy, ucinać wyniki lub buforować kontekst. Podaję rozmiary treści dostępnych agentowi w `o200k_base`, bez narzutu całej rozmowy, obrazów i tokenów rozumowania. Rzeczywiste koszty konkretnej sesji wymagałyby telemetrii klienta.

### Granice przeglądu

Próby są sekwencyjne i dotyczą odczytu projektów, geometrii, netlisty, skryptów, walidatorów i dokumentacji. Nie mierzyłem przepustowości wielu klientów, edycji przez otwarty KiCad, renderowania obrazów, opóźnień dostawców ani zewnętrznych solverów. `net_dump` korzysta z lokalnego KiCada przy budowaniu netlisty. Pomiary EMC służą wyłącznie ocenie kosztu wykonania kodu. Nie oceniałem poprawności elektrycznej projektów ani ich zgodności z normami.
