# Przegląd wydajności pcbcraft i zużycia tokenów przez agenta

31 grudnia 2026 · `c7b0c0fab67052bc12cbd52a3755e1a48080eed5` · [Czas i pamięć](wydajnosc.md) · [Tokeny i przykłady Rhai](tokeny.md) · [Metoda i odtworzenie](metoda.md) · [Wyniki pomiarów](wyniki/)

**Najpierw warto zapewnić agentowi małe, użyteczne odpowiedzi i dostęp do pełnych danych z tego samego przebiegu.** Na największej płytce `board_summary` przekroczyło limit MCP już na etapie rozpoznania projektu. W innej próbie na tej płytce serwer przez 148,8 s liczył EMC, po czym odesłał jedynie komunikat o za dużym raporcie. Agent musiałby zmienić sposób pobrania wyniku i ponownie uruchomić test.

## Kolejność prac

Przegląd obejmuje 13 ustaleń. P1 oznacza zablokowanie typowej czynności albo duży, zmierzony koszt na realnej płytce ze wskazaną przyczyną. P2 obejmuje pozostałe powtarzalne koszty, niespójności i przypadki graniczne. P3 zależy od sposobu integracji klienta. Każdy punkt zawiera dowód, miejsca w kodzie i proponowany test po zmianie.

| Priorytet | Co zmienić | Najważniejsza obserwacja |
|---|---|---|
| P1 · [T1](tokeny.md#t1) | Dodać krótki widok płytki i wyszukiwanie nazw | Dla `video` serwer zwrócił 29 157 tokenów, dla Jetsona odmówił odpowiedzi. Obrys, warstwy i liczebności przez skrypt zajęły odpowiednio 80 i 121 tokenów |
| P1 · [T2](tokeny.md#t2) | Oddzielić wynik testu od pełnego raportu i pozwolić zachować oba | `NetNames` bez nowych ustaleń zwrócił 26 221 tokenów. Do sprawdzenia zmiany wystarczyły 123. `RoutingAngles` w JSON przekroczył limit |
| P1 · [W1](wydajnosc.md#w1) | Wydzielić opcjonalne obliczenia indukcyjności i ograniczyć pamięć solvera | W izolowanej próbie `converter-loop` czas wyniósł 107,8 s z oszacowaniami i 3,7 s bez nich. W JSON różniło się tylko osiem dopisków w nH |
| P1 · [W5](wydajnosc.md#w5) | Grupować kształty raz w skryptach, potem rozważyć indeks w silniku | Kopia `cap-loops.rhai` dla U7 i U65 działała 11,3× i 8,4× szybciej z identycznym wynikiem |
| P1 · [W3](wydajnosc.md#w3) | Ograniczyć wyszukiwanie styków do pobliskiej miedzi | `net_dump` dla GND trwał 2,43 s po rozgrzaniu. Podwojenie liczby segmentów prostej ścieżki zwiększało czas wyznaczania połączeń ok. czterokrotnie |
| P2 · [T3](tokeny.md#t3), [T4](tokeny.md#t4), [W6](wydajnosc.md#w6) | Ujednolicić `inline`, objąć limitem uwagi i przygotowywać tylko potrzebny format | Te same dane zajęły 29 368 lub 55 534 tokeny. W próbie granicznej MCP wysłało ponad 300 KiB uwag. Przy pełnym zrzucie CM5 szczyt RSS osiągnął 425 MiB przed odmową |
| P2 · [W2](wydajnosc.md#w2) | Pomijać kosztowny podtest przed rozpoczęciem analizy | Przy 18 pominiętych kontrolach `return-path` w `tests.skipped` kosztował 3 023 ms wobec 278 ms z `enabled: false` |
| P2 · [W4](wydajnosc.md#w4), [W7](wydajnosc.md#w7) | Współdzielić graf netlisty i parsowanie pliku PCB w obrębie zadania | Przy odpowiedzi o jednej sieci proces ponownie czytał 102,5 MiB. Różne widoki tej samej płytki oddzielnie uruchamiają parser i przechowują wyniki |
| P2 · [T5](tokeny.md#t5) | Obsłużyć odnośnik do metody w `script_api` | Odnośnik do `.pad` pobrał całą stronę `Board` o długości 10 006 tokenów |
| P3 · [T6](tokeny.md#t6) | Sprawdzić, ile schematów narzędzi rzeczywiście widzi model | Katalog 52 narzędzi miał 19 051 tokenów. Koszt w rozmowie zależy od klienta |

## Co agent może zrobić już teraz

- **Utrzymać jedną sesję MCP w wersji `release`.** Na `video` pierwsze podsumowanie trwało 129 ms, przy kolejnych wywołaniach w tym samym procesie mediana spadła do 3 ms. Przy znanej sieci lub elemencie od razu zadać konkretne pytanie.
- **Dobierać zakres wyniku do decyzji.** [Próba C1–C10](tokeny.md#sesja) kosztowała 2 536 tokenów w dziesięciu zapytaniach i 349 w jednym skrypcie z tymi samymi wymaganymi polami. Po doliczeniu pierwszego pobrania indeksu API koszt skryptu wzrósł do 2 048. Przy pojedynczym pytaniu o element prostsze jest narzędzie bezpośrednie.
- **Przy dużych testach zachować raport podczas pierwszego przebiegu.** [Przykład Rhai](tokeny.md#t2) zapisuje cały JSON, a agentowi przekazuje stan, podliczenia i próbkę błędów. W skrypcie należy odczytać stan testu z danych. Przy geometrii ograniczyć obszar i filtry, a przy odbiorze JSON przez MCP pominąć `output="inline"`.

## Wiarygodność i zakres

Wykonałem pomiary na pięciu lokalnych projektach, w tym czterech demonstracyjnych z KiCada 10.0.9, oraz na syntetycznej sieci o stałej długości. W tabelach są łącznie 163 wywołania `tools/call` z powtórzeniami i 21 osobno mierzonych operacji w Rust. [Skrypt podstawowy](repro.py) używa rzeczywistych wywołań MCP i CLI. [Próby Rust](phases.rs) izolują poszczególne funkcje. [Eksperyment EMC](emc.py) oddziela pomiary niezmienionego programu od instrumentowanej kopii. W repozytorium zmiany dotyczą wyłącznie tego przeglądu.

Wyniki dotyczą tej maszyny i wybranych operacji. Długie próby EMC są pojedynczymi obserwacjami. Tokeny to pomiar tekstu w `o200k_base`. Nie mam telemetrii zużycia ani rozliczeń klienta. [Metoda](metoda.md) opisuje sposób liczenia, ograniczenia i dane potrzebne do powtórzenia prób.
