"""Dopisuje albo zastępuje werdykty w ../werdykty.json; wejście: lista JSON na stdin."""
import json,sys,pathlib
P=pathlib.Path(__file__).resolve().parent.parent/"werdykty.json"
POLA=["id","werdykt","rodzaj","waga","metoda","liczby","zrodlo","korekta","uzasadnienie","poprawka"]
W={"potwierdzony","czesciowo","obalony","nierozstrzygniety"}
R={"blad-implementacji","blad-metody","udokumentowane-ograniczenie","opis","brak-funkcji","poprawne"}
def klucz(d): return ("ZPN".index(d["id"][0]),int(d["id"][1:]))
def sprawdz(d):
    assert list(d)==POLA,(d.get("id"),list(d)); assert d["werdykt"] in W,d["id"]; assert d["rodzaj"] in R,d["id"]
    assert d["waga"] in {"wysoka","srednia","niska","brak"},d["id"]
    assert d["metoda"] and set(d["metoda"])<={"uruchomienie","rachunek","lektura","zrodlo"},d["id"]
    assert d["uzasadnienie"],d["id"]
if __name__=="__main__":
    dane={d["id"]:d for d in (json.loads(P.read_text()) if P.exists() else [])}
    for d in json.load(sys.stdin):
        d={k:d.get(k,"") for k in POLA}; sprawdz(d); dane[d["id"]]=d
    lista=sorted(dane.values(),key=klucz); P.write_text(json.dumps(lista,ensure_ascii=False,indent=1)+"\n")
    print(len(lista),"wpisów")
