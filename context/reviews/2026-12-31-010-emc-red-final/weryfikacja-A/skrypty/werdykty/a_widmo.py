W("Z01", "potwierdzony", "blad-implementacji", "niska", "uruchomienie lektura zrodlo",
  "58 dBµV przy 5 MHz, limity 56/60: zakres 4,996–5,004 MHz failed (−2 dB), 5,000–5,004 MHz passed (+2 dB), 4,996–5,000 MHz failed",
  "47 CFR 15.107(a) (govinfo, wyd. 2023): „The lower limit applies at the band edges”; dokumentacja SpectrumLimits: na stopniu liczy się niższy limit",
  "", "Błąd wychodzi tylko, gdy ktoś zacznie zakres dokładnie na granicy pasma i ma punkt dokładnie na niej. Program sam obiecuje niższy limit na stopniu, więc jest to niezgodność z własnym opisem.",
  "W `LimitLine::between` zachować na końcu zakresu niższy z limitów pasm stykających się w tym punkcie (także pasmo skrócone do punktu).")
W("Z02", "potwierdzony", "blad-metody", "niska", "uruchomienie lektura",
  "punkty 49 dBµV przy 1 i 2 MHz, korekcja +10 dB przy 1,5 MHz, limit 50: passed, zapas 1 dB; prawdziwa wartość mogła wynosić 59 dBµV",
  "", "Przykład jest sztuczny: w prawdziwym śladzie punkty leżą co ułamek RBW, a krzywa sondy, kabla lub sieci sztucznej zmienia się między nimi o dużo mniej niż 1 dB. Realnie dotyczy filtrów o stromym zboczu i rzadkich śladów w skali logarytmicznej.",
  "Dla `swept` limit przy punkcie jest brany jako najniższy w przedziale do sąsiadów, a korekcja tylko w punkcie. To niespójność samego programu.",
  "Przy `swept` dodawać największą korekcję z przedziału do sąsiednich punktów (węzły tabeli w środku plus końce).")
W("Z03", "czesciowo", "blad-metody", "niska", "uruchomienie rachunek lektura",
  "RBW 120 Hz, wiersz 100 Hz: passed; RBW 90 Hz i 10 Hz: brak wyniku (nie ma harmonicznych 1 i 3). Prążek 50 Hz w środku odległym o 50 Hz jest tłumiony przez filtr 120 Hz (−6 dB) o 4,2 dB (Gauss)",
  "Dokumentacja SpectrumLimits, akapit o harmonicznych (docs/tests/SpectrumLimits.md:110–112)",
  "Kontrola luk nie jest po prostu wyłączona: zastępuje ją sprawdzenie, czy przy każdej harmonicznej jest punkt w granicach połowy RBW. Odczyt 40 dBµV przy 100 Hz i RBW 120 Hz naprawdę ogranicza prążki 50 i 150 Hz do około 44–46 dBµV, więc `passed` przy limicie 50 jest w tym przykładzie słuszny; możliwy błąd to do około 6 dB na brzegu filtru.",
  "Jedna próbka może zaliczyć sąsiednie harmoniczne tylko wtedy, gdy RBW jest większe od odstępu harmonicznych. Dla 50 Hz i RBW 120 Hz jest to źle dobrany pomiar, a nie typowe użycie; IEC 61000-4-7 (zakres do 2 kHz, okno 5 Hz) to osobna metoda, której test nie obiecuje.",
  "Gdy RBW > f podstawowej, dać uwagę, że harmoniczne nie są rozdzielone.")
W("Z04", "potwierdzony", "blad-metody", "niska", "uruchomienie rachunek zrodlo",
  "ton 57 dBµV 60 kHz za końcem: RBW 100 kHz 48,33 dBµV, 120 kHz 50,98 dBµV; różnica 2,65 dB (Gauss) lub 2,11 dB (filtr 4-obwodowy) wobec granicy programu 1,58 dB; program passed wobec failed. RBW 1 MHz, wymagane 120 kHz, ton 500 kHz za końcem: 70 dBµV brak wyniku, 75 i 80 dBµV fałszywe failed",
  "R&S 1EF106 (z wyszukiwarki): filtry RBW do 10 MHz są bliskie Gaussa; karta R&S FSC: selektywność 60 dB:3 dB < 5, „Gaussian type filters”",
  "Dotyczy tylko sygnału leżącego poza ocenianym zakresem lub za stopniem limitu. Wewnątrz zakresu maksimum śladu wypada na samym tonie i granica 0…20·log10 jest poprawna.",
  "Na zboczu filtru stosunek odczytów rośnie z odległością i nie ma stałej granicy. Potrzebny jest silny sygnał tuż za końcem zakresu i różne RBW, więc w praktyce rzadkie.",
  "Przy RBW innym niż w limicie dać uwagę, że punkty bliżej końca zakresu lub stopnia niż 1 RBW mogą być z sąsiedztwa.")
W("Z05", "potwierdzony", "blad-metody", "srednia", "uruchomienie rachunek zrodlo",
  "SpectrumLimits (9 kHz RBW, krok 4 kHz): 495 i 495,6 kHz failed, 490, 487, 485, 480 kHz passed; ślad 401/1001 punktów: 490 failed, 485 passed. FrequencyResponse, rezonans 480 kHz, limit 40 Ω, wpisane 500 kHz: Q = 70 daje 217 Ω w całym zakresie (failed) i 38,9 Ω na harmonicznych (passed); przy Q = 10 i wpisanych 570 kHz 99,9 Ω wobec 27,8 Ω, też passed",
  "Karta TPS54331 (SLVS839), tabela „Switching frequency”: 456/570/684 kHz przy 12 V i 25 °C, czyli ±20 %",
  "Próg w SpectrumLimits nie jest stały: zależy od RBW i odstępu punktów (u mnie 490 kHz już przechodziło przy kroku 4 kHz). W FrequencyResponse przykład 226 Ω wobec 40 Ω wymaga Q około 70 i częstotliwości bliskiej wpisanej; przy tolerancji ±20 % wystarcza Q = 10.",
  "Tolerancja przetwornic ±10…20 % jest zwykła, więc sprawdzanie filtru lub śladu wyłącznie przy nominalnym n·f może przepuścić rezonans albo prawdziwy pik. Dokumentacja każe wpisać częstotliwość zmierzoną i pisze, że oceniono tylko harmoniczne, dlatego nie jest to waga wysoka.",
  "Dodać `tolerancePercent` (lub `from`/`to` przy wpisie częstotliwości) i dla każdej harmonicznej brać najgorszą wartość w przedziale n·f·(1±t).")
W("Z06", "potwierdzony", "blad-implementacji", "niska", "uruchomienie lektura",
  "poziom 52, limit 50, rezerwa −3 dB: passed z tekstem „margin −2.000 dB”; rezerwa 0 i 3 dB: failed; SpectrumLimits odrzuca ujemną rezerwę",
  "docs/tests/EMCValidator.md: „A margin below 0 fails”", "",
  "Trzeba samemu wpisać ujemną rezerwę, a wynik pokazuje ujemny zapas. Mimo to stan `passed` przeczy dokumentacji.",
  "W schemacie `designMarginDb` dodać `minimum: 0`.")
W("P04", "potwierdzony", "poprawne", "brak", "uruchomienie rachunek",
  "0 dBm = 106,99 dBµV w 50 Ω (10·log10(50) + 90); 1 V = 120, 1 mV = 60, 1 µV = 0 dBµV", "", "", "Własny rachunek i odczyt programu są zgodne.", "")
W("P05", "potwierdzony", "poprawne", "brak", "lektura rachunek",
  "szczyt ≥ QP ≥ średnia, szczyt ≥ RMS ≥ średnia; QP wobec RMS nieokreślone", "", "",
  "Wynika z definicji detektorów: średnia nie przekracza wartości skutecznej (nierówność Jensena), a żaden detektor nie wskaże więcej niż szczyt. Kolejność QP i RMS zależy od częstości powtarzania, więc program słusznie jej nie rozstrzyga.", "")
W("P06", "czesciowo", "blad-metody", "niska", "rachunek uruchomienie",
  "ton w paśmie: 0 dB; szum: 10·log10; impulsy: 20·log10 (1,58 dB dla 100→120 kHz); na zboczu filtru 2,1–2,65 dB dla tonu 60 kHz obok",
  "jak w Z04", "Poprawne dla sygnału, którego maksimum leży w ocenianym zakresie. Nie jest to granica dla punktów na zboczu filtru od silnego sygnału za końcem zakresu lub za stopniem limitu (Z04).",
  "Sprzeczność z Z04 rozstrzygam na korzyść Z04, ale tylko na krawędziach.", "jak w Z04")
W("P07", "potwierdzony", "poprawne", "brak", "uruchomienie rachunek",
  "limit 66→56 dBµV przy 273,861 kHz: 61,0 dB (dokładnie połowa w log f); luka 10 kHz przy RBW 9 kHz: brak wyniku; odstęp 4,5 kHz: przechodzi", "", "",
  "W zwykłym użyciu działa. Wyjątki brzegowe opisują Z01, Z02 i Z04.", "")
