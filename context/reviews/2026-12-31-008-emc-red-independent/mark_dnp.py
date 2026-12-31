"""Oznacza w pliku .kicad_pcb wszystkie kondensatory (C*) i diody (D*) jako DNP.
Użycie: python3 -I mark_dnp.py PLIK.kicad_pcb"""
import re, sys
t = open(sys.argv[1], encoding='utf8').read()
out, pos, n = [], 0, 0
for m in re.finditer(r'\(footprint "', t):
    if m.start() < pos: continue
    depth, i, quoted = 0, m.start(), False
    while True:
        c = t[i]
        if quoted:
            if c == '\\': i += 1
            elif c == '"': quoted = False
        elif c == '"': quoted = True
        elif c == '(': depth += 1
        elif c == ')':
            depth -= 1
            if depth == 0: break
        i += 1
    block = t[m.start():i + 1]
    ref = re.search(r'\(property "Reference" "([^"]+)"', block)
    if ref and re.fullmatch(r'[CD]\d+', ref[1]):
        new = re.sub(r'\(attr ([^)]*)\)', lambda a: a[0] if 'dnp' in a[1] else f'(attr {a[1].strip()} dnp)', block, count=1)
        n += new != block; block = new
    out += [t[pos:m.start()], block]; pos = i + 1
out.append(t[pos:])
open(sys.argv[1], 'w', encoding='utf8').write(''.join(out)); print("oznaczone jako DNP:", n)
