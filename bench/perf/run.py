#!/usr/bin/env python3
"""The performance suite (PROMPT.md §10.2): builds every program in Glass, Rust, Go and C,
checks that all versions print the same output, times them with hyperfine and measures
peak memory, then writes REPORT.md.

    bench/perf/run.py [--runs N] [--only NAME,...] [--quick] [--glass PATH]
    bench/perf/run.py --vm [--only NAME,...]

Needs hyperfine, GNU time (/usr/bin/time), rustc, go and cc. --quick uses small inputs and
3 runs (a smoke test, not a measurement); --rerender rewrites REPORT.md from the last
measurement (after editing NOTES.md, which is appended to it); --no-report prints the
table and leaves REPORT.md and the saved measurement alone. A run with --only replaces just
those programs' rows of the saved measurement. Builds go to bench/perf/build/, generated
inputs to bench/perf/data/ (both ignored by git). Every benchmark process runs with a 4 GiB
address-space limit and a CPU-time limit.

A Glass version the native backend can't compile yet (`glass build` reports E0920) is
recorded as "not yet native": the other versions are still checked and timed, and the
report lists the program under "Pending native support", outside the geometric means and
targets. --vm checks those Glass versions instead: it runs every Glass version on the VM
(`glass run`) at the quick size and compares its output with the other languages'.
"""
import argparse
import json
import math
import os
import re
import resource
import shutil
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
BUILD = os.path.join(HERE, "build")
DATA = os.path.join(HERE, "data")

CORES = os.cpu_count() or 1

# name: argument(s) ("arg", "quick") or stdin file ("stdin", from gen_data.py), description,
# and optionally the grants its Glass version needs ("allow") and extra C flags ("cflags").
PROGRAMS = {
    "fib": {"arg": "35", "quick": "25", "what": "recursive calls, Int arithmetic"},
    "binary_trees": {"arg": "18", "quick": "12", "what": "allocating and freeing small recursive values"},
    "nbody": {"arg": "5000000", "quick": "50000", "what": "Float arithmetic on a list of structs, in place"},
    "spectral_norm": {"arg": "2000", "quick": "200", "what": "nested loops over Float lists"},
    "fannkuch": {"arg": "10", "quick": "8", "what": "permutations of a small Int list, in place"},
    "mandelbrot": {"arg": "4000", "quick": "400", "what": "Float arithmetic in a tight loop"},
    "csv_groupby": {"stdin": "sales.csv", "what": "parse 2M CSV rows from stdin, groups[k].push(row), aggregate"},
    "word_freq": {"stdin": "words.txt", "what": "split 5M words from stdin, count in a map, sort"},
    "k_nucleotide": {"stdin": "fasta.txt", "what": "count the k-mers of a 12.5M-base sequence in a map"},
    "sort_records": {"arg": "10000000", "quick": "100000", "what": "build 10M records, sort them by key"},
    "json": {"stdin": "orders.json", "what": "decode 100 MB of JSON into typed structs, aggregate, encode"},
    "regex_log": {"stdin": "app.log", "what": "match 1M log lines against a regex, count per category"},
    "tokenizer": {"stdin": "source.txt", "what": "tokenize 30 MB of source character by character with slice"},
    "http_json": {"arg": "50000", "quick": "500", "allow": ["net=listen:18431", "net=127.0.0.1:18431"],
                  "what": "JSON POSTs to a handler over loopback, 8 clients, a connection each"},
    "shared_map_scan": {"arg": f"4000000 {CORES}", "quick": f"40000 {CORES}", "cflags": ["-pthread"],
                        "what": "one task per core looks up 64M keys in a shared 4M-entry map"},
    "par_map": {"arg": "40000", "quick": "100", "cflags": ["-pthread"],
                "what": "par_map over 40k blocks of Collatz chains"},
}

LANGS = ["glass", "rust", "go", "c"]
MEM_LIMIT = 4 << 30


def limit():
    resource.setrlimit(resource.RLIMIT_AS, (MEM_LIMIT, MEM_LIMIT))
    resource.setrlimit(resource.RLIMIT_CPU, (300, 300))


def sh(cmd, **kw):
    r = subprocess.run(cmd, capture_output=True, text=True, **kw)
    if r.returncode != 0:
        sys.exit(f"command failed: {' '.join(cmd)}\n{r.stdout}{r.stderr}")
    return r


def tool_versions(glass):
    out = {}
    out["glass"] = "glass build --release (LLVM " + llvm_version() + ")"
    out["rust"] = sh(["rustc", "--version"]).stdout.strip() + " (-C opt-level=3)"
    out["go"] = sh(["go", "version"]).stdout.strip()
    out["c"] = sh(["cc", "--version"]).stdout.splitlines()[0] + " (-O2)"
    return out


def llvm_version():
    try:
        return subprocess.run(["llvm-config", "--version"], capture_output=True, text=True).stdout.strip()
    except OSError:
        return "?"


def allow_flags(spec):
    return [f for a in spec.get("allow", []) for f in ("--allow", a)]


def build(name, glass, langs=LANGS):
    """Builds every version of a program. Returns ({lang: exe}, why the Glass version isn't
    native yet, or None)."""
    src = os.path.join(HERE, name)
    spec = PROGRAMS[name]
    os.makedirs(BUILD, exist_ok=True)
    exes = {}
    pending = None
    for lang in langs:
        out = os.path.join(BUILD, f"{name}-{lang}")
        if lang == "glass":
            path = os.path.join(src, "main.gls")
            cmd = [glass, "build", "--release"] + allow_flags(spec) + ["-o", out, path]
        elif lang == "rust":
            path = os.path.join(src, "main.rs")
            cmd = ["rustc", "--edition", "2021", "-C", "opt-level=3", "-o", out, path]
        elif lang == "go":
            path = os.path.join(src, "main.go")
            cmd = ["go", "build", "-o", out, path]
        else:
            path = os.path.join(src, "main.c")
            cmd = ["cc", "-O2"] + spec.get("cflags", []) + ["-o", out, path, "-lm"]
        if not os.path.exists(path):
            continue
        if lang == "glass":
            r = subprocess.run(cmd, capture_output=True, text=True, cwd=src)
            missing = re.search(r"error\[E0920\]: (.*)", r.stdout + r.stderr)
            if r.returncode != 0 and missing:
                pending = missing.group(1).strip()
                continue
            if r.returncode != 0:
                sys.exit(f"command failed: {' '.join(cmd)}\n{r.stdout}{r.stderr}")
        else:
            sh(cmd, cwd=src, env=dict(os.environ, GO111MODULE="off"))
        exes[lang] = out
    return exes, pending


def command(exe, spec, quick):
    """Returns (shell command for hyperfine, arguments, stdin file or None)."""
    if "stdin" in spec:
        data = os.path.join(DATA, "quick" if quick else "full", spec["stdin"])
        return f"{exe} < {data}", [], data
    arg = spec["quick"] if quick else spec["arg"]
    return f"{exe} {arg}", arg.split(), None


def run_once(exe, args, data, prefix=()):
    """Runs once; returns stdout."""
    stdin = open(data, "rb") if data else subprocess.DEVNULL
    p = subprocess.run(list(prefix) + [exe] + args, stdin=stdin, capture_output=True, preexec_fn=limit)
    if data:
        stdin.close()
    if p.returncode != 0:
        sys.exit(f"{' '.join(list(prefix) + [exe])} failed with status {p.returncode}:\n{p.stderr.decode()}")
    return p.stdout


def peak_rss(exe, args, data):
    """Peak resident memory of one run, in MiB (GNU time's %M: it forks from a small
    process, so the figure isn't inflated by this script's own memory)."""
    stdin = open(data, "rb") if data else subprocess.DEVNULL
    p = subprocess.run(["/usr/bin/time", "-f", "%M", exe] + args, stdin=stdin,
                       stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, preexec_fn=limit)
    if data:
        stdin.close()
    return int(p.stderr.strip().splitlines()[-1]) / 1024.0


def hyperfine(cmds, runs, warmup):
    out = os.path.join(BUILD, "hyperfine.json")
    args = ["hyperfine", "--style", "none", "--runs", str(runs), "--warmup", str(warmup), "--export-json", out]
    for c in cmds:
        args.append(f"ulimit -v {MEM_LIMIT // 1024}; ulimit -t 300; {c}")
    sh(args)
    with open(out) as f:
        return [r["median"] for r in json.load(f)["results"]]


def geomean(xs):
    xs = [x for x in xs if x and x > 0]
    return math.exp(sum(math.log(x) for x in xs) / len(xs)) if xs else float("nan")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=10)
    ap.add_argument("--only")
    ap.add_argument("--quick", action="store_true")
    # The most recently built glass (its own profile doesn't change the code it emits).
    builds = [os.path.join(ROOT, "target", p, "glass") for p in ("release", "debug")]
    builds = [b for b in builds if os.path.exists(b)]
    default_glass = max(builds, key=os.path.getmtime) if builds else None
    ap.add_argument("--glass", default=default_glass, help="the compiler (its own build profile doesn't change the code it emits)")
    ap.add_argument("--no-report", action="store_true", help="print the table; don't write REPORT.md or build/results.json")
    ap.add_argument("--rerender", action="store_true", help="rewrite REPORT.md from build/results.json without measuring")
    ap.add_argument("--vm", action="store_true", help="check the Glass versions on the VM against the others at the quick size; no timing")
    a = ap.parse_args()
    if a.rerender:
        with open(os.path.join(BUILD, "results.json")) as f:
            saved = json.load(f)
        report = render(saved["rows"], saved["versions"], saved["runs"], False)
        with open(os.path.join(HERE, "REPORT.md"), "w") as f:
            f.write(report)
        print("wrote bench/perf/REPORT.md")
        return
    if not a.glass or not os.path.exists(a.glass):
        sys.exit(f"no glass at {a.glass}: build it with `cargo build -p glass_cli` or pass --glass")
    runs = 3 if a.quick else a.runs
    names = a.only.split(",") if a.only else list(PROGRAMS)
    for name in names:
        if name not in PROGRAMS:
            sys.exit(f"unknown program {name}; the programs are {', '.join(PROGRAMS)}")
    quick = a.quick or a.vm
    sub = os.path.join(DATA, "quick" if quick else "full")
    wanted = {PROGRAMS[n]["stdin"] for n in names if "stdin" in PROGRAMS[n]}
    missing = sorted(f for f in wanted if not os.path.exists(os.path.join(sub, f)))
    if missing:
        sh([sys.executable, os.path.join(HERE, "gen_data.py"), sub, "--only", ",".join(missing)]
           + (["--scale", "0.01"] if quick else []))
    if a.vm:
        vm_check(names, a.glass)
        return
    rows = []
    for name in names:
        spec = PROGRAMS[name]
        exes, pending = build(name, a.glass)
        outputs = {}
        for lang, exe in exes.items():
            _, args, data = command(exe, spec, a.quick)
            outputs[lang] = run_once(exe, args, data)
        ref_lang = next(iter(outputs))
        ref = outputs[ref_lang]
        for lang, out in outputs.items():
            if out != ref:
                sys.exit(f"{name}: {lang} prints something else than {ref_lang}:\n--- {ref_lang}\n{ref.decode()}\n--- {lang}\n{out.decode()}")
        langs = list(exes)
        cmds = [command(exes[l], spec, a.quick)[0] for l in langs]
        medians = hyperfine(cmds, runs, 1)
        mem = {}
        for l in langs:
            _, args, data = command(exes[l], spec, a.quick)
            mem[l] = max(peak_rss(exes[l], args, data) for _ in range(3))
        row = {"name": name, "what": spec["what"], "size": spec.get("stdin") or (spec["quick"] if a.quick else spec["arg"]),
               "time": dict(zip(langs, medians)), "mem": mem}
        if pending:
            row["pending"] = pending
        rows.append(row)
        print(f"{name}: " + ", ".join(f"{l} {row['time'][l] * 1000:.0f} ms / {mem[l]:.1f} MiB" for l in langs)
              + (f"; glass: not yet native ({pending})" if pending else ""), flush=True)
    versions = tool_versions(a.glass)
    if not a.quick and not a.no_report:
        saved = os.path.join(BUILD, "results.json")
        if a.only and os.path.exists(saved):
            # Keep the other programs' last measurement.
            with open(saved) as f:
                old = [r for r in json.load(f)["rows"] if r["name"] not in names]
            order = {n: i for i, n in enumerate(PROGRAMS)}
            rows = sorted(old + rows, key=lambda r: order.get(r["name"], len(order)))
        with open(saved, "w") as f:
            json.dump({"rows": rows, "versions": versions, "runs": runs}, f, indent=1)
    report = render(rows, versions, runs, a.quick)
    if a.no_report or a.quick:
        print(report)
    else:
        with open(os.path.join(HERE, "REPORT.md"), "w") as f:
            f.write(report)
        print("wrote bench/perf/REPORT.md")


def vm_check(names, glass):
    """Runs every Glass version on the VM at the quick size and checks that it prints what
    the other languages print. Native support doesn't matter here."""
    for name in names:
        spec = PROGRAMS[name]
        exes, _ = build(name, glass, langs=[l for l in LANGS if l != "glass"])
        outputs = {}
        for lang, exe in exes.items():
            _, args, data = command(exe, spec, True)
            outputs[lang] = run_once(exe, args, data)
        src = os.path.join(HERE, name, "main.gls")
        _, args, data = command(src, spec, True)
        prefix = [glass, "run"]
        # glass run FILE [--allow ...] -- ARGS
        vm = run_once(src, allow_flags(spec) + (["--"] + args if args else []), data, prefix=prefix)
        for lang, out in outputs.items():
            if out != vm:
                sys.exit(f"{name}: glass (VM) prints something else than {lang}:\n--- glass\n{vm.decode()}\n--- {lang}\n{out.decode()}")
        print(f"{name}: glass on the VM prints the same as {', '.join(outputs)}", flush=True)


def fmt_ms(t):
    return "–" if t is None else (f"{t * 1000:.0f}" if t >= 0.1 else f"{t * 1000:.1f}")


def render(rows, versions, runs, quick):
    pending = [r for r in rows if "glass" not in r["time"]]
    rows = [r for r in rows if "glass" in r["time"]]
    L = []
    L.append("# Performance suite (§10.2)\n")
    L.append("Generated by `bench/perf/run.py`" + (" with --quick (NOT a measurement)" if quick else "") + ". "
             f"Median wall time of {runs} runs (hyperfine, 1 warmup) and peak resident memory (max of 3 runs), "
             "release builds, one machine. Lower is better; ratios above 1.00 mean Glass is slower.\n")
    try:
        cpu = [l.split(":", 1)[1].strip() for l in open("/proc/cpuinfo") if l.startswith("model name")][0]
    except (OSError, IndexError):
        cpu = "?"
    L.append(f"Machine: {cpu}, {os.cpu_count()} threads, Linux. Toolchains: " + "; ".join(f"{k}: {v}" for k, v in versions.items()) + ".\n")
    if rows:
        render_glass(L, rows)
    if pending:
        render_pending(L, pending)
    notes = os.path.join(HERE, "NOTES.md")
    if os.path.exists(notes):
        L.append(open(notes).read())
    return "\n".join(L) + "\n"


def render_glass(L, rows):
    L.append("## Wall time (ms)\n")
    L.append("| program | what it measures | Glass | Rust | Go | C | Glass/Go | Glass/Rust | Glass/C |")
    L.append("|---|---|---:|---:|---:|---:|---:|---:|---:|")
    for r in rows:
        t = r["time"]
        g = t.get("glass")
        ratio = lambda o: f"{g / t[o]:.2f}" if o in t and g else "–"
        L.append(f"| {r['name']} ({r['size']}) | {r['what']} | {fmt_ms(g)} | {fmt_ms(t.get('rust'))} | {fmt_ms(t.get('go'))} | "
                 f"{fmt_ms(t.get('c'))} | {ratio('go')} | {ratio('rust')} | {ratio('c')} |")
    gm = {o: geomean([r["time"]["glass"] / r["time"][o] for r in rows if o in r["time"]]) for o in ("go", "rust", "c")}
    L.append(f"| **geometric mean** | | | | | | **{gm['go']:.2f}** | **{gm['rust']:.2f}** | **{gm['c']:.2f}** |")
    best = min(rows, key=lambda r: r["time"]["glass"] / r["time"]["go"])
    rest = [r for r in rows if r is not best]
    gx = {o: geomean([r["time"]["glass"] / r["time"][o] for r in rest if o in r["time"]]) for o in ("go", "rust", "c")}
    L.append(f"| geometric mean without {best['name']} | | | | | | {gx['go']:.2f} | {gx['rust']:.2f} | {gx['c']:.2f} |")
    L.append("")
    L.append("## Peak memory (MiB)\n")
    L.append("| program | Glass | Rust | Go | C | Glass/Go |")
    L.append("|---|---:|---:|---:|---:|---:|")
    for r in rows:
        m = r["mem"]
        f = lambda o: f"{m[o]:.1f}" if o in m else "–"
        L.append(f"| {r['name']} | {f('glass')} | {f('rust')} | {f('go')} | {f('c')} | {m['glass'] / m['go']:.2f} |")
    mg = geomean([r["mem"]["glass"] / r["mem"]["go"] for r in rows])
    L.append(f"| **geometric mean** | | | | | **{mg:.2f}** |")
    L.append("")
    worst = max(rows, key=lambda r: r["time"]["glass"] / r["time"]["go"])
    worst_go = worst["time"]["glass"] / worst["time"]["go"]
    worst_rust = max(r["time"]["glass"] / r["time"]["rust"] for r in rows)
    worst_c = max(r["time"]["glass"] / r["time"]["c"] for r in rows if "c" in r["time"])
    worst_c_name = max((r for r in rows if "c" in r["time"]), key=lambda r: r["time"]["glass"] / r["time"]["c"])["name"]
    ok = lambda b: "met" if b else "**missed**"
    L.append("## Targets\n")
    L.append("| target | value | status |")
    L.append("|---|---|---|")
    L.append(f"| geometric-mean runtime faster than Go | {gm['go']:.2f}× Go | {ok(gm['go'] < 1.0)} |")
    L.append(f"| no program more than 1.5× slower than Go | worst {worst_go:.2f}× ({worst['name']}) | {ok(worst_go <= 1.5)} |")
    L.append(f"| geometric-mean peak memory no higher than Go's | {mg:.2f}× Go | {ok(mg <= 1.0)} |")
    L.append(f"| stretch: geometric mean within 1.5× of Rust | {gm['rust']:.2f}× Rust | {ok(gm['rust'] <= 1.5)} |")
    L.append(f"| stretch: geometric mean within 1.5× of C | {gm['c']:.2f}× C | {ok(gm['c'] <= 1.5)} |")
    L.append(f"| stretch: no program worse than 3× Rust | worst {worst_rust:.2f}× | {ok(worst_rust <= 3.0)} |")
    L.append(f"| stretch: no program worse than 3× C | worst {worst_c:.2f}× ({worst_c_name}) | {ok(worst_c <= 3.0)} |")
    L.append("")


def render_pending(L, rows):
    L.append("## Pending native support\n")
    L.append("These programs are in the suite and their versions agree, but `glass build` can't compile "
             "their Glass version yet (E0920), so they have no Glass column and are left out of the "
             "geometric means and targets above. `run.py --vm` checks their Glass versions on the VM. "
             "The last column is the first feature the native backend reported missing.\n")
    L.append("| program | what it measures | Rust ms | Go ms | C ms | Rust MiB | Go MiB | C MiB | waiting for |")
    L.append("|---|---|---:|---:|---:|---:|---:|---:|---|")
    for r in rows:
        t, m = r["time"], r["mem"]
        f = lambda o: f"{m[o]:.1f}" if o in m else "–"
        missing = re.findall(r"`([^`]*)`", r.get("pending", ""))
        why = ", ".join(f"`{x}`" for x in missing) if missing else r.get("pending", "")
        L.append(f"| {r['name']} ({r['size']}) | {r['what']} | {fmt_ms(t.get('rust'))} | {fmt_ms(t.get('go'))} | "
                 f"{fmt_ms(t.get('c'))} | {f('rust')} | {f('go')} | {f('c')} | {why} |")
    L.append("")


if __name__ == "__main__":
    main()
