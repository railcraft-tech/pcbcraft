"""Reproduce the review with the release binary, copies of KiCad demos and o200k_base.

Usage: python3 repro.py OUTPUT [--demos DIR]
No network in the test cases. Cargo dependencies and the tokenizer need to be cached.
"""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import re
import shutil
import statistics
import subprocess as sp
import sys
import tempfile
import time

import tiktoken

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
JET = "jetson-agx-thor-baseboard"
CM = "cm5_minima"
BOARDS = ["two-resistors", "stickhub", CM, "video", JET]
HEADER = ("project\tcase\tstatus\tn\tmedian_ms\tsamples_ms\trchar_B\tRSS_KiB\tHWM_KiB"
          "\tparams_tok\tblocks_B\ttext_tok\trefused_KiB")
ENC = tiktoken.get_encoding("o200k_base")
OVERVIEW = "let b=board(); [b.outline,b.layers,b.parts.len,b.nets.len]"
PER_NET = """let b=board(); let counts=#{};
for n in b.nets { counts[n.name]=b.shapes(#{source:"track",net:n.name}).len; }
counts"""
ONE_PASS = """let b=board(); let counts=#{};
for n in b.nets { counts[n.name]=0; }
for t in b.shapes(#{source:"track"}) { if t.net in counts { counts[t.net]+=1; } }
counts"""
GROUP = """let pads_by_ref = #{};
for p in b.shapes(#{source:"pad", layer:outer}) {
    let r = p.ref;
    if r == () || !r.starts_with("C") { continue; }
    if r in pads_by_ref { pads_by_ref[r].push(p); } else { pads_by_ref[r] = [p]; }
}
"""


def compact(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"))


def tok(s):
    return len(ENC.encode_ordinary(s))


def sizes(strings):
    return "+".join(str(len(s.encode())) for s in strings), sum(map(tok, strings))


def build(work):
    # Use the actual dependency paths, including Cargo's per-package output layout.
    messages = sp.check_output(["cargo", "build", "--release", "--locked", "--offline",
                                "--bin", "pcbcraft", "--message-format=json"], cwd=ROOT)
    dirs, libs = set(), {}
    for msg in map(json.loads, messages.splitlines()):
        if msg["reason"] != "compiler-artifact":
            continue
        name = msg["target"]["name"]
        if name == "pcbcraft" and msg["executable"]:
            binary = Path(msg["executable"])
        for f in msg["filenames"]:
            dirs.add(Path(f).parent)
            if f.endswith(".rlib") and msg["profile"]["opt_level"] == "3":
                libs[name] = f
    cmd = ["rustc", "--edition=2021", "-O", HERE / "phases.rs", "-o", work / "phases"]
    for directory in sorted(dirs):
        cmd.extend(["-L", "dependency=" + str(directory)])
    for name in ["pcbcraft_kicad", "pcbcraft_application", "pcbcraft_domain", "serde_json"]:
        cmd.extend(["--extern", f"{name}={libs[name]}"])
    sp.run(cmd, check=True)
    return binary


def sources(work, demos, out):
    info = {"python": platform.python_version(), "system": platform.system(),
            "arch": platform.machine(), "tiktoken": tiktoken.__version__, "encoding": ENC.name}
    for cmd in [["git", "rev-parse", "HEAD"], ["rustc", "-V"], ["kicad-cli", "version"]]:
        info[cmd[0]] = sp.check_output(cmd, cwd=ROOT, text=True).strip()
    for board in BOARDS:
        src = ROOT / "crates/cli/tests/fixtures" / board if board == BOARDS[0] else demos / board
        dest = work / board
        dest.mkdir()
        files = sorted(f for f in src.glob("*.kicad_*")
                       if f.suffix in [".kicad_pcb", ".kicad_sch", ".kicad_pro", ".kicad_dru"])
        digest = hashlib.sha256()
        for f in files:
            shutil.copy2(f, dest)
            digest.update(f.name.encode() + b"\0" + f.read_bytes())
        pcb, = dest.glob("*.kicad_pcb")
        info[board] = {"files": len(files), "pcb_bytes": pcb.stat().st_size,
                       "all_bytes": sum(f.stat().st_size for f in files),
                       "files_sha256": digest.hexdigest()}
    (out / "environment.json").write_text(json.dumps(info, indent=2) + "\n")


def counters(pid):
    proc = Path("/proc") / str(pid)
    fields = (proc / "io").read_text() + (proc / "status").read_text()
    values = dict(re.findall(r"^(rchar|VmRSS|VmHWM):\s+(\d+)", fields, flags=re.M))
    return tuple(int(values[k]) for k in ["rchar", "VmRSS", "VmHWM"])


class Mcp:
    def __init__(self, binary, cwd, table):
        self.binary, self.cwd, self.table = binary, cwd, table
        self.seq = 0

    def __enter__(self):
        self.p = sp.Popen([self.binary, "mcp"], cwd=self.cwd, stdin=sp.PIPE, stdout=sp.PIPE)
        self.rpc("initialize", {"protocolVersion": "2025-03-26", "capabilities": {},
                                "clientInfo": {"name": "review", "version": "1"}})
        self.rpc("notifications/initialized", {}, notify=True)
        return self

    def __exit__(self, *exc):
        self.p.stdin.close()
        try:
            self.p.wait(timeout=5)
        except sp.TimeoutExpired:
            self.p.kill()
            self.p.wait()
        self.p.stdout.close()

    def rpc(self, method, params, notify=False):
        self.seq += 1
        data = {"jsonrpc": "2.0", "method": method, "params": params}
        if not notify:
            data["id"] = self.seq
        line = (compact(data) + "\n").encode()
        before = counters(self.p.pid)[0]
        start = time.perf_counter_ns()
        self.p.stdin.write(line)
        self.p.stdin.flush()
        if notify:
            return
        response = self.p.stdout.readline()
        ms = (time.perf_counter_ns() - start) / 1e6
        read, rss, hwm = counters(self.p.pid)
        reply = json.loads(response)
        assert reply["id"] == self.seq and "result" in reply, reply.get("error")
        return reply["result"], ms, read - before, rss, hwm

    def case(self, label, name, /, n=1, expect="ok", **args):
        params = {"name": name, "arguments": {"cwd": str(self.cwd), **args}}
        samples = []
        for i in range(n):
            result, elapsed, read, rss, hwm = self.rpc("tools/call", params)
            blocks = [part["text"] for part in result["content"]]
            limit = re.search(r"reply is (\d+) kB, more than", blocks[-1])
            status = "limit" if limit else ("fail" if result.get("isError") else "ok")
            assert status == expect, (label, status, blocks[0][:300])
            if not i:
                first, first_read = blocks, read
            samples.append(elapsed)
        # Request estimate normalises only the temporary directory in cwd.
        params["arguments"]["cwd"] = "/work"
        fields = [self.cwd.name, label, status, len(samples), f"{statistics.median(samples):.3f}",
                  ",".join(f"{v:.3f}" for v in samples), first_read, rss, hwm, tok(compact(params)),
                  *sizes(first), limit[1] if limit else "-"]
        print(*fields, sep="\t", file=self.table, flush=True)
        return first[0]


def catalog(m, out):
    rows = ["source\tbytes\to200k_base"]

    def add(key, s):
        rows.append(f"{key}\t{len(s.encode())}\t{tok(s)}")

    tools = m.rpc("tools/list", {})[0]["tools"]
    add(f"tools/list ({len(tools)})", compact(tools))
    selected = {"board_summary", "board_rules", "geometry_find_symbol", "geometry_check",
                "geometry_find_free", "script_api", "script_run"}
    add("subset/7", compact([t for t in tools if t["name"] in selected]))
    for tool in tools:
        del tool["inputSchema"]["properties"]["cwd"]["description"]
    add("without repeated cwd description", compact(tools))
    for f in sorted((ROOT / "dist/.skills").glob("*/SKILL.md")):
        add(f.parent.name, f.read_text())
    for skill, start, end in [("pcbcraft", "## Geometry", "## Changing"),
                              ("pcbcraft-scripting", "## Rules", "## Propose")]:
        s = (ROOT / "dist/.skills" / skill / "SKILL.md").read_text()
        add(skill + "/" + start[3:], s[s.index(start):s.index(end)])
    index = m.case("index", "script_api")
    for obj in ["Board", "Draft", "tools", "geometry_check", "SchematicDraft"]:
        s = m.case("api/" + obj, "script_api", object=obj)
        if obj == "Board":
            linked = m.case("api/anchor", "script_api", object="Board.md#padreference-number")
            assert s == linked
            add("Board/pad section", s[s.index("### .pad("):s.index("### .pads(")])
            m.case("api/Board.json", "script_api", object=obj, format="json")
    assert "Board" in index
    (out / "tokens.tsv").write_text("\n".join(rows) + "\n")
    # Diagnostic stress test. Distinct warnings on different integers, no file writes.
    m.case("notes/stress", "script_run", arg=["arg=1"],
           source='let x=(ARGS.arg=="1"); for i in 0..2100 { let bad=(i==i.to_string()); } 42')


def boards(binary, work, table, out):
    info = ["board\tparts\tnets\tcache_bytes\tCLI_bytes\tCLI_tokens\tCLI_median_ms\tCLI_samples_ms"]
    for board in BOARDS:
        cwd = work / board
        print("board", board, file=sys.stderr)
        expected = "limit" if board == JET else "ok"
        with Mcp(binary, cwd, table) as m:
            m.case("summary/first", "board_summary", expect=expected)
            s = m.case("summary/repeat", "board_summary", 5, expect=expected)
            small = json.loads(m.case("overview", "script_run", 3, source=OVERVIEW))
            if board == BOARDS[0]:
                catalog(m, out)
            else:
                m.case("rules/GND", "board_rules", 5, net="GND")
        with Mcp(binary, cwd, table) as m:
            m.case("summary/disk", "board_summary", expect=expected)
            if board == CM:
                for side in [2, 3]:
                    win = f"83-{83+side}x53-{53+side}"
                    std = m.case(f"window/{side}", "geometry_dump", 3, window=win)
                    explicit = m.case(f"inline/{side}", "geometry_dump", 3, window=win,
                                      output="inline", expect="limit" if side == 3 else "ok")
                    if side == 2:
                        assert json.loads(std) == json.loads(explicit)
                m.case("dump/all", "geometry_dump", expect="limit")
                m.case("dump/repeat", "geometry_dump", 3, expect="limit")
            if board == "stickhub":
                m.case("dump/all", "geometry_dump", expect="limit")
        # No server process for the CLI. The binary cache already exists.
        times = []
        for _ in range(3):
            start = time.perf_counter_ns()
            text = sp.check_output([binary, "board", "summary"], cwd=cwd)
            times.append((time.perf_counter_ns() - start) / 1e6)
        value = json.loads(text)
        parts, nets = value["footprints"], value["nets"]
        assert small == [value["outline"], value["copperLayers"], len(parts), len(nets)]
        if board != JET:
            assert json.loads(s)["footprints"] == parts and json.loads(s)["nets"] == nets
        cache, = (cwd / ".pcbcraft/geometry").glob("*.bin")
        info.append(f"{board}\t{len(parts)}\t{len(nets)}\t{cache.stat().st_size}\t{len(text)}"
                    f"\t{tok(text.decode())}\t{statistics.median(times):.3f}\t"
                    + ",".join(f"{n:.3f}" for n in times))
    (out / "boards.tsv").write_text("\n".join(info) + "\n")


def scripts(m, notes):
    slow = m.case("shapes/per-net", "script_run", 3, source=PER_NET)
    fast = m.case("shapes/one-pass", "script_run", 3, source=ONE_PASS)
    assert slow == fast
    counts = json.loads(fast)
    notes.append(f"same track counts ({len(counts)} nets, {sum(counts.values())} shapes)")
    original = (ROOT / "dist/.skills/pcbcraft/scripts/cap-loops.rhai").read_text()
    changed = original.replace("let pairs = #{};", GROUP + "let pairs = #{};").replace(
        'b.shapes(#{ ref: part.ref, source: "pad", layer: outer })', "(pads_by_ref[part.ref] ?? [])")
    (m.cwd / "original.rhai").write_text(original)
    (m.cwd / "grouped.rhai").write_text(changed)
    for chip in ["U7", "U65"]:
        args = ["chip=" + chip]
        a = m.case(chip + "/original", "script_run", 3, file="original.rhai", arg=args)
        b = m.case(chip + "/grouped", "script_run", 3, file="grouped.rhai", arg=args)
        assert a == b and json.loads(a)["loops"]
        notes.append(f"cap-loops {chip} outputs equal, {len(a.encode())} bytes")


def agent(m, notes):
    # The same request for locations and nets of ten known capacitors.
    refs = [f"C{i}" for i in range(1, 11)]
    rows = []
    m.case("prepare", "board_rules", net="GND")
    for ref in refs:
        result = json.loads(m.case("find/" + ref, "geometry_find_symbol", reference=ref))
        rows.append([result["reference"], result["at"], [p["net"] for p in result["pads"]]])
    source = ('let b=board(); let rows=[]; for r in ' + compact(refs) +
              ' { let p=b.part(r); rows.push([r,p.at,p.pads.map(|x| x.net)]); } rows')
    answer = m.case("find/batch", "script_run", source=source)
    assert json.loads(answer) == rows
    notes.append("C1-C10 refs, anchors and ordered net lists equal")


def tests(m, notes):
    spec = {"project": JET + ".kicad_pro"}
    for kind in ["NetNames", "RoutingAngles"]:
        case = {"type_name": kind, "spec": spec}
        m.case(kind + "/human", "tests_single_run", expect="fail", **case)
        is_large = kind == "RoutingAngles"
        raw = m.case(kind + "/json", "tests_single_run", 3, format="json",
                     expect="limit" if is_large else "fail", **case)
        prefix = ('let r=tests_single_run(#{type_name:"' + kind +
                  '",spec:#{project:"' + spec["project"] + '"}')
        projection = ('}); write_text("report.json",to_json(r)); #{ok:r.ok, summary:r.summary, all:r.findings.len, '
                      'errors:r.findings.filter(|f| f.severity=="error").extract(0,2)}')
        triage = json.loads(m.case(kind + "/triage", "script_run", source=prefix + projection))
        assert not triage["ok"] and triage["all"] > 0
        saved = json.loads((m.cwd / "report.json").read_text())
        assert len(saved["findings"]) == triage["all"] and saved["summary"] == triage["summary"]
        if not is_large:
            assert saved == json.loads(raw)
        notes.append(f"{kind} {triage['summary']} findings={triage['all']}")
        if is_large:
            continue
        m.case("baseline/save", "tests_single_run", format="json", expect="fail",
               save_baseline="old.json", **case)
        full = json.loads(m.case("baseline/full", "tests_single_run", 3, format="json",
                                 baseline="old.json", **case))
        s = prefix + ',baseline:"old.json"}); #{ok:r.ok,summary:r.summary,baseline:r.baseline,' \
            'findings:r.findings,broken:r.broken,missing:r.missing}'
        short = json.loads(m.case("baseline/short", "script_run", 3, source=s))
        assert full["findings"] == [] and full["baseline"]["new"] == 0
        assert all(full.get(k) == v for k, v in short.items())
        notes.append(f"baseline {full['baseline']} {len(full['tests'])} test rows, no new findings")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--demos", type=Path, default=Path("/usr/share/kicad/demos"))
    args = parser.parse_args()
    args.out.mkdir(exist_ok=True, parents=True)
    notes = []
    with tempfile.TemporaryDirectory(prefix="pcb-review-") as scratch:
        work = Path(scratch).resolve()
        binary = build(work)
        sources(work, args.demos, args.out)
        with (args.out / "runs.tsv").open("w") as table:
            print(HEADER, file=table)
            boards(binary, work, table, args.out)
            with Mcp(binary, work / "stickhub", table) as m:
                agent(m, notes)
            with Mcp(binary, work / JET, table) as m:
                m.case("net/first", "net_dump", name="/CSI/CAM0.CSI2_CLK+")
                m.case("net/two-pins", "net_dump", 5, name="/CSI/CAM0.CSI2_CLK+")
                m.case("net/GND", "net_dump", 3, name="GND")
                m.case("net/GND.json", "net_dump", name="GND", format="json")
                tests(m, notes)
            with Mcp(binary, work / JET, table) as m:
                m.case("prepare", "script_run", source="board().shapes()[0].window")
                scripts(m, notes)
        (args.out / "checks.txt").write_text("\n".join(notes) + "\n")
        with (args.out / "phases.tsv").open("w") as output:
            sp.run([work / "phases", *(next((work / d).glob("*.kicad_pro")) for d in [JET, CM])],
                   stdout=output, check=True)


if __name__ == "__main__":
    main()
