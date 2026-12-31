"""Sprawdza ../werdykty.json: komplet identyfikatorów, pola, dozwolone wartości; wypisuje podsumowanie."""
import json,collections
from zapisz import P,sprawdz
d=json.loads(P.read_text()); ids=[x["id"] for x in d]
[sprawdz(x) for x in d]
chce={f"Z{i:02}" for i in range(1,69)}|{f"P{i:02}" for i in range(1,18)}
assert len(ids)==len(set(ids)); assert chce<=set(ids),chce-set(ids); assert all(i[0]=="N" for i in set(ids)-chce)
for i in d: assert all(isinstance(v,str) for k,v in i.items() if k!="metoda"),i["id"]
print("poprawny; wpisów",len(d),"nowe",sorted(set(ids)-chce))
for grupa in "ZPN":
    g=[x for x in d if x["id"][0]==grupa]
    for pole in ("werdykt","rodzaj","waga"): print(grupa,pole,dict(collections.Counter(x[pole] for x in g)))
for w in ("czesciowo","obalony","nierozstrzygniety"): print(w,[x["id"] for x in d if x["werdykt"]==w])
for w in ("wysoka","srednia","brak"): print("waga",w,[x["id"] for x in d if x["waga"]==w])
print("bez uruchomienia:",[x["id"] for x in d if "uruchomienie" not in x["metoda"]])
