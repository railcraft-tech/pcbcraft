"""Optional, expensive EMC experiment. Instrument only a temporary source tree."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess as sp
import tempfile
import time

from repro import ROOT, JET, Mcp, compact

CHECKS = """ground-plane decoupling io-filtering switching-copper converter-loop clock-routing
via-stitching board-edge return-path crosstalk esd-path port-protection inductor-leakage
diff-pair-skew pair-impedance stackup cavity-resonance harmonic-limits""".split()


def instrument(lab):
    # The trace records elapsed time per expansion, including building the network.
    def insert(file, needle, extra, after=False, replace=False):
        path = lab / "crates" / file
        s = path.read_text()
        assert s.count(needle) == 1
        path.write_text(s.replace(needle, extra if replace else (needle + extra if after else extra + needle)))

    file = "application/src/field/inductance.rs"
    insert(file, "let ways = Ways::new(board, self.stack, &area);", """
            let tid = std::thread::current().id();
            let start = std::time::Instant::now();
            let part = board.shapes[question.pads[0]].reference.as_deref().unwrap_or("-");
            eprintln!("TRACE begin {:?} {} {}", tid, part, reach);
            """)
    insert(file, "let is_whole = window.x_min", """
            eprintln!("TRACE done {:?} {} {}", tid, next.is_some(), start.elapsed().as_millis());
            """)
    insert("domain/src/field/inductance/circuit.rs", "let count = ends.len();", """
        eprintln!("TRACE pieces {:?} {}", std::thread::current().id(), count);""", after=True)
    insert("domain/src/field/inductance/circuit.rs", "own.flux = own.loops.iter()", """
        eprintln!("TRACE loops {:?} {}", std::thread::current().id(), own.loops.len());
        """)
    # Change one call for the diagnostic comparison. No setting of pcbcraft does this.
    insert("application/src/validate/emc/converter_loop.rs", "copper.nh(model, own, nearest);",
           'if std::env::var_os("REVIEW_OMIT_NH").is_some() { None } else { copper.nh(model, own, nearest) };', replace=True)
    env = dict(os.environ, CARGO_TARGET_DIR=str(lab / "target"))
    sp.run(["cargo", "build", "--release", "--locked", "--offline", "--bin", "pcbcraft",
            "--jobs", "6"], cwd=lab, env=env, check=True)
    return lab / "target/release/pcbcraft"


def spec(*enabled):
    return {"project": JET + ".kicad_pro", "checks": {k: {"enabled": k in enabled} for k in CHECKS}}


def mcp_runs(binary, cwd, out):
    from repro import HEADER
    with (out / "emc-mcp.tsv").open("w") as table:
        print(HEADER, file=table, flush=True)
        with Mcp(binary, cwd, table) as m:
            base = {"project": JET + ".kicad_pro", "checks": {"pair-impedance": {"enabled": False}}}
            m.case("all-except-impedance", "tests_single_run", expect="limit",
                   type_name="EMCValidator", spec=base, format="json")
            base["checks"]["converter-loop"] = {"enabled": False}
            m.case("also-no-converter", "tests_single_run", expect="limit",
                   type_name="EMCValidator", spec=base, format="json")
        config = cwd / "pcbcraft.yaml"
        config.write_text("tests:\n  skipped: [EMCValidator.return-path]\n")
        with Mcp(binary, cwd, table) as m:
            for label, checks, n in [("prepare", [], 1), ("disabled", [], 3),
                                     ("skipped", ["return-path"], 3)]:
                report = json.loads(m.case(label, "tests_single_run", n, type_name="EMCValidator",
                                           spec=spec(*checks), format="json"))
                assert report["summary"]["skipped"] == len(CHECKS) and not report["findings"]
        config.unlink()


def windows(log, out):
    active = {}
    rows = ["part\treach_mm\tpieces\tloops\tway\twall_ms"]
    for s in log.splitlines():
        if not s.startswith("TRACE "):
            continue
        _, event, thread, *values = s.split()
        if event == "begin":
            active[thread] = values
        elif event in ["pieces", "loops"]:
            active[thread].extend(values)
        else:
            assert event == "done"
            row = active.pop(thread)
            rows.append("\t".join(row + ["-"] * (4 - len(row)) + values))
    assert not active and len(rows) > 1
    (out / "windows.tsv").write_text("\n".join(rows) + "\n")


def comparison(binary, cwd, out):
    results = []
    lines = ["run\twall_ms\tuser_ms\tsystem_ms\tHWM_KiB\tstatus\tjson_sha256"]
    for label in ["omit-nH", "with-nH"]:
        env = os.environ.copy()
        env.pop("REVIEW_OMIT_NH", None)
        if label == "omit-nH":
            env["REVIEW_OMIT_NH"] = "1"
        with tempfile.TemporaryFile() as stdout, tempfile.TemporaryFile() as stderr:
            start = time.perf_counter()
            p = sp.Popen([binary, "tests", "single-run", "EMCValidator", "--format", "json"],
                         env=env, cwd=cwd, stdin=sp.PIPE, stdout=stdout, stderr=stderr)
            p.stdin.write(compact(spec("converter-loop")).encode())
            p.stdin.close()
            _, status, usage = os.wait4(p.pid, 0)
            p.returncode = os.waitstatus_to_exitcode(status)
            elapsed = time.perf_counter() - start
            stdout.seek(0)
            stderr.seek(0)
            raw, log = stdout.read(), stderr.read().decode()
            assert p.returncode in [0, 1], log[-500:]
            if label == "with-nH":
                windows(log, out)
            else:
                assert "TRACE begin" not in log
            result = json.loads(raw)
            assert result["summary"]["skipped"] == len(CHECKS) - 1
            results.append(result)
            lines.append(f"{label}\t{elapsed*1000:.0f}\t{usage.ru_utime*1000:.0f}\t"
                         f"{usage.ru_stime*1000:.0f}\t{usage.ru_maxrss}\t{p.returncode}\t"
                         + hashlib.sha256(raw).hexdigest())
    # Remove only the descriptive estimate and verify *all* other JSON fields.
    cleaned, n = re.subn(r" and about [0-9.]+ nH", "", compact(results[1]))
    assert n > 0 and json.loads(cleaned) == results[0]
    lines.append(f"# Identical parsed JSON after removing {n} nH estimates.")
    (out / "comparison.tsv").write_text("\n".join(lines) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--demos", type=Path, default=Path("/usr/share/kicad/demos"))
    parser.add_argument("--trace", action="store_true", help="also build a temporary instrumented copy")
    args = parser.parse_args()
    args.out.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(prefix="pcb-emc-") as scratch:
        tmp = Path(scratch).resolve()
        cwd = tmp / JET
        cwd.mkdir()
        for f in (args.demos / JET).glob("*.kicad_*"):
            if f.suffix in [".kicad_pro", ".kicad_pcb", ".kicad_sch", ".kicad_dru"]:
                shutil.copy2(f, cwd)
        mcp_runs(ROOT / "target/release/pcbcraft", cwd, args.out)
        if args.trace:
            lab = tmp / "lab"
            lab.mkdir()
            for f in ["Cargo.toml", "Cargo.lock"]:
                shutil.copy2(ROOT / f, lab)
            for d in ["crates", "dist", "docs", "tools"]:
                shutil.copytree(ROOT / d, lab / d)
            comparison(instrument(lab), cwd, args.out)


if __name__ == "__main__":
    main()
