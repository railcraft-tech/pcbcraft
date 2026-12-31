"""Składa skrypty/werdykty/*.py w werdykty.json i sprawdza kompletność oraz dozwolone wartości."""
import json, os, glob, runpy, sys, collections
here = os.path.dirname(os.path.abspath(__file__)); out = []
def W(id, werdykt, rodzaj, waga, metoda, liczby, zrodlo, korekta, uzasadnienie, poprawka):
    out.append(dict(id=id, werdykt=werdykt, rodzaj=rodzaj, waga=waga, metoda=metoda.split(), liczby=liczby, zrodlo=zrodlo, korekta=korekta, uzasadnienie=uzasadnienie, poprawka=poprawka))
for f in sorted(glob.glob(here + "/werdykty/*.py")): runpy.run_path(f, {"W": W})
json.dump(out, open(os.path.join(here, "..", "werdykty.json"), "w"), ensure_ascii=False, indent=1)
o = json.load(open(os.path.join(here, "..", "werdykty.json")))
want = [f"Z{i:02}" for i in range(1, 69)] + [f"P{i:02}" for i in range(1, 18)]
ids = [x["id"] for x in o]
print("brakuje:", [i for i in want if i not in ids]); print("podwójne:", [i for i, n in collections.Counter(ids).items() if n > 1]); print("dodatkowe:", [i for i in ids if i not in want])
ok = {"werdykt": {"potwierdzony", "czesciowo", "obalony", "nierozstrzygniety"}, "rodzaj": {"blad-implementacji", "blad-metody", "udokumentowane-ograniczenie", "opis", "brak-funkcji", "poprawne"}, "waga": {"wysoka", "srednia", "niska", "brak"}}
for x in o:
    for k, v in ok.items():
        if x[k] not in v: print("ZŁA WARTOŚĆ", x["id"], k, x[k])
    if not set(x["metoda"]) <= {"uruchomienie", "rachunek", "lektura", "zrodlo"}: print("ZŁA METODA", x["id"], x["metoda"])
print(collections.Counter(x["werdykt"] for x in o)); print({w: [x["id"] for x in o if x["waga"] == w and x["id"][0] != "P"] for w in ("wysoka", "srednia")})
