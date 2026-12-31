"""diff.py <before.json> <after.json> [check]: findings that went and came, by check."""
import json, sys
a, b = (json.load(open(p)) for p in sys.argv[1:3]); only = sys.argv[3] if len(sys.argv) > 3 else None
limit = int(sys.argv[4]) if len(sys.argv) > 4 else 6
for pro in a:
    name = pro.split("/")[-1]
    if "error" in a[pro] or "error" in b[pro]:
        print("##", name, "ERROR", a[pro].get("error", "")[:100], "|", b[pro].get("error", "")[:200]); continue
    def by(d):
        r = {}
        for f in d["findings"]: r.setdefault(f.get("subtest") or f["test"], set()).add((f["severity"], f["message"]))
        return r
    x, y = by(a[pro]), by(b[pro])
    st = lambda d: {t.get("subtest") or t["test"]: t for t in d["tests"]}
    s, t = st(a[pro]), st(b[pro])
    print("##", name, a[pro]["seconds"], "->", b[pro]["seconds"], "s")
    for check in t:
        if check == "converter-loop": continue
        if only and check != only: continue
        went, came = x.get(check, set()) - y.get(check, set()), y.get(check, set()) - x.get(check, set())
        old = s.get(check, {}).get("status"); new = t[check]["status"]
        if not went and not came and old == new and not only: continue
        print(f"  {check}: {old} -> {new}, {len(x.get(check, ()))} -> {len(y.get(check, ()))} findings", "|", "; ".join(t[check].get("notes", []))[:160])
        for sign, group in (("-", went), ("+", came)):
            for sev, m in sorted(group)[:limit]: print("     ", sign, sev, m[:170])
            if len(group) > limit: print("     ", sign, len(group) - limit, "more")
