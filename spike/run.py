#!/usr/bin/env python3
"""Phase 0 memory-model spike runner (PROMPT.md §9.2, Phase 0).

Builds the Rust model of Glass and the idiomatic Go programs, generates inputs with fixed
seeds, checks that both produce identical stdout, and times them: median wall time over
N runs, peak RSS, and user+sys CPU time from /usr/bin/time -v (resource.getrusage if
/usr/bin/time is missing).

Usage:
    python3 spike/run.py                 # everything, 7 runs each
    python3 spike/run.py --runs 5
    python3 spike/run.py --only knucleotide,csv
    python3 spike/run.py --skip-extras   # main table only

Writes spike/results/results.json and spike/results/results.md (tables).
Python 3 standard library only.
"""

import argparse
import hashlib
import json
import math
import os
import platform
import random
import re
import resource
import shutil
import statistics
import subprocess
import sys
import time

SPIKE = os.path.dirname(os.path.abspath(__file__))
RUST = os.path.join(SPIKE, "rust")
GO = os.path.join(SPIKE, "go")
BIN = os.path.join(SPIKE, "bin")
DATA = os.path.join(SPIKE, "data")
RESULTS = os.path.join(SPIKE, "results")
RBIN = os.path.join(RUST, "target", "release")
RBIN_FAST = os.path.join(RUST, "target", "fastalloc", "release")
RBIN_SSO = os.path.join(RUST, "target", "sso", "release")
RBIN_SSO_FAST = os.path.join(RUST, "target", "sso-fastalloc", "release")
GNU_TIME = "/usr/bin/time" if os.path.exists("/usr/bin/time") else None

# Input sizes. Chosen so each program runs roughly 0.5-5 s and stays well under 3 GB.
SIZES = {
    "fasta_n": 2_000_000,    # fasta N: sections of 2N, 3N, 5N nucleotides (THREE = 10M)
    "csv_rows": 2_000_000,
    "json_records": 500_000,
    "trees_depth": 21,
    "par_n": 5_000_000,
    "par_rounds": 4,
}
NAIVE_SIZES = [10_000, 20_000, 40_000, 80_000, 160_000]
# glibc tunables that stop per-thread heaps from being trimmed and re-grown on every
# alloc/free cycle (sensitivity run only).
PROPOSED = "PROPOSED: SSO + mimalloc stand-in (+ view lookup)"
GLIBC_TUNED = "glibc.malloc.trim_threshold=2147483647:glibc.malloc.top_pad=67108864"


def log(*a):
    print(*a, file=sys.stderr, flush=True)


# --------------------------------------------------------------------------- build


def build():
    log("== build: cargo build --release --offline")
    subprocess.run(["cargo", "build", "--release", "--offline"], cwd=RUST, check=True)
    log("== build: cargo build --release --offline --features fastalloc (sensitivity only)")
    subprocess.run(["cargo", "build", "--release", "--offline", "--features", "fastalloc",
                    "--target-dir", os.path.join(RUST, "target", "fastalloc")], cwd=RUST, check=True)
    for feats, tdir in (("sso", "sso"), ("sso,fastalloc", "sso-fastalloc")):
        log(f"== build: cargo build --release --offline --features {feats} (sensitivity only)")
        subprocess.run(["cargo", "build", "--release", "--offline", "--features", feats,
                        "--target-dir", os.path.join(RUST, "target", tdir)], cwd=RUST, check=True)
    os.makedirs(BIN, exist_ok=True)
    env = dict(os.environ, GOTOOLCHAIN="local", GOFLAGS="-mod=mod")
    for p in ["binarytrees", "knucleotide", "csvgroupby", "jsondecode", "parread"]:
        log(f"== build: go build ./{p}")
        subprocess.run(["go", "build", "-o", os.path.join(BIN, "go_" + p), "./" + p],
                       cwd=GO, env=env, check=True)
    # Go-side sensitivity: the same jsondecode source built with the json v2 engine.
    exp = ",".join(filter(None, [os.environ.get("GOEXPERIMENT", ""), "jsonv2"]))
    log(f"== build: GOEXPERIMENT={exp} go build ./jsondecode (sensitivity only)")
    subprocess.run(["go", "build", "-o", os.path.join(BIN, "go_jsondecode_v2"), "./jsondecode"],
                   cwd=GO, env=dict(env, GOEXPERIMENT=exp), check=True)


# --------------------------------------------------------------------------- inputs


def stamp_ok(path, params):
    st = path + ".params"
    return os.path.exists(path) and os.path.exists(st) and open(st).read() == json.dumps(params)


def write_stamp(path, params):
    with open(path + ".params", "w") as f:
        f.write(json.dumps(params))


def gen_fasta(path, n):
    """The Benchmarks Game fasta generator (same LCG: IM=139968, IA=3877, IC=29573, seed
    42). Section ONE repeats a fixed sequence (a stand-in for the ALU string), TWO and
    THREE draw from the IUB and Homo sapiens tables. Because the LCG has period 139968,
    the number of distinct long k-mers stays bounded, as in the real benchmark."""
    params = {"kind": "fasta", "n": n, "v": 2}
    if stamp_ok(path, params):
        return
    log(f"== generate {path}")
    IM, IA, IC = 139968, 3877, 29573
    repeat = ("GGCCGGGCGCGGTGGCTCACGCCTGTAATCCCAGCACTTTGGGAGGCCGAGGCGGGCGGATCACCTGAGGTCAGGAG"
              "TTCGAGACCAGCCTGGCCAACATGGTGAAACCCCGTCTCTACTAAAAATACAAAAATTAGCCGGG")
    iub = [("a", .27), ("c", .12), ("g", .12), ("t", .27)] + [(c, .02) for c in "BDHKMNRSVWY"]
    homo = [("a", 0.3029549426680), ("c", 0.1979883004921),
            ("g", 0.1975473066391), ("t", 0.3015094502008)]

    def table(probs):
        cum, acc = [], 0.0
        for c, p in probs:
            acc += p
            cum.append((acc, c))
        out = []
        for s in range(IM):
            r = s / IM
            for p, c in cum:
                if r < p:
                    out.append(c)
                    break
            else:
                out.append(cum[-1][1])
        return out

    t_iub, t_homo = table(iub), table(homo)
    # One full period of the LCG starting from seed 42.
    seeds, s = [], 42
    for _ in range(IM):
        s = (s * IA + IC) % IM
        seeds.append(s)
    assert s == 42, "LCG period is not IM"

    def section(tab, start, length):
        period = "".join(tab[x] for x in seeds)
        reps = (start + length) // IM + 2
        return (period * reps)[start:start + length]

    def wrap(seq):
        return "\n".join(seq[i:i + 60] for i in range(0, len(seq), 60))

    one = (repeat * (2 * n // len(repeat) + 1))[:2 * n]
    two = section(t_iub, 0, 3 * n)
    three = section(t_homo, (3 * n) % IM, 5 * n)
    with open(path, "w") as f:
        f.write(">ONE Homo sapiens alu\n" + wrap(one) + "\n")
        f.write(">TWO IUB ambiguity codes\n" + wrap(two) + "\n")
        f.write(">THREE Homo sapiens frequency\n" + wrap(three) + "\n")
    write_stamp(path, params)


REGIONS = ["us-east", "us-west", "us-central", "ca-central", "eu-west", "eu-central",
           "eu-north", "ap-south", "ap-northeast", "ap-southeast", "sa-east", "af-south"]


def gen_csv(path, rows, seed=1):
    params = {"kind": "csv", "rows": rows, "seed": seed, "v": 1}
    if stamp_ok(path, params):
        return
    log(f"== generate {path}")
    r = random.Random(seed)
    weights = [12, 10, 4, 3, 9, 8, 3, 6, 7, 5, 2, 1]
    products = [f"sku-{i:05d}" for i in range(1000)]
    regs = r.choices(REGIONS, weights=weights, k=rows)
    prods = r.choices(products, k=rows)
    amts = [r.randrange(100, 100_000) for _ in range(rows)]
    with open(path, "w") as f:
        f.write("region,product,amount_cents\n")
        f.write("\n".join(f"{a},{b},{c}" for a, b, c in zip(regs, prods, amts)))
        f.write("\n")
    write_stamp(path, params)


def csv_prefix(src, dst, rows):
    params = {"kind": "csv-prefix", "rows": rows, "src": os.path.basename(src)}
    if stamp_ok(dst, params):
        return
    with open(src) as f, open(dst, "w") as g:
        for i, line in enumerate(f):
            if i > rows:
                break
            g.write(line)
    write_stamp(dst, params)


def gen_json(path, n, seed=2):
    params = {"kind": "json", "n": n, "seed": seed, "v": 1}
    if stamp_ok(path, params):
        return
    log(f"== generate {path}")
    r = random.Random(seed)
    first = ["Ada", "Grace", "Linus", "Barbara", "Ken", "Margaret", "José", "Zoë", "Øyvind",
             "Mónica", "Jürgen", "李", "Ngozi", "Priya", "Ólafur", "Dennis", "Frances", "Edsger"]
    last = ["Lovelace", "Hopper", "Torvalds", "Liskov", "Thompson", "Hamilton", "García",
            "Ritchie", "Allen", "Dijkstra", "Okafor", "Sharma", "Müller", "Nakamura"]
    vocab = ["alpha", "beta", "gamma", "delta", "prod", "staging", "eu", "us", "batch",
             "urgent", "low", "billing", "search", "ml", "infra", "web", "mobile", "legacy"]
    notes = ["ok", "needs review", 'said "ship it"', "line1\nline2", "tab\there", "naïve café",
             "see ticket #42", "réservé", "emoji ✓ done"]
    recs = []
    for i in range(n):
        rec = {
            "name": f"{r.choice(first)} {r.choice(last)} {i}",
            "id": r.randrange(1, 10**12),
            "score": round(r.uniform(0, 1000), 2),
            "active": r.random() < 0.5,
            "tags": r.sample(vocab, r.randrange(0, 6)),
        }
        u = r.random()
        if u < 0.33:
            rec["note"] = r.choice(notes)
        elif u < 0.66:
            rec["note"] = None
        if r.random() < 0.05:
            rec["extra"] = {"source": "import", "weights": [1, 2.5, -3], "ok": True}
        recs.append(rec)
    with open(path, "w") as f:
        json.dump(recs, f, ensure_ascii=False, indent=None)
    write_stamp(path, params)


def generate():
    os.makedirs(DATA, exist_ok=True)
    gen_fasta(os.path.join(DATA, "fasta.txt"), SIZES["fasta_n"])
    gen_csv(os.path.join(DATA, "sales.csv"), SIZES["csv_rows"])
    gen_json(os.path.join(DATA, "records.json"), SIZES["json_records"])
    for k in NAIVE_SIZES:
        csv_prefix(os.path.join(DATA, "sales.csv"), os.path.join(DATA, f"sales_{k}.csv"), k)


# --------------------------------------------------------------------------- running

TIME_RE = {
    "rss_kb": re.compile(r"Maximum resident set size \(kbytes\): (\d+)"),
    "user": re.compile(r"User time \(seconds\): ([\d.]+)"),
    "sys": re.compile(r"System time \(seconds\): ([\d.]+)"),
}


def run_once(cmd, env=None):
    """Run cmd; return (stdout, stderr_without_time_report, wall_s, rss_mb, cpu_s)."""
    full_env = dict(os.environ, **(env or {}))
    if GNU_TIME:
        t0 = time.perf_counter()
        p = subprocess.run([GNU_TIME, "-v"] + cmd, capture_output=True, text=True, env=full_env)
        wall = time.perf_counter() - t0
        if p.returncode != 0:
            raise RuntimeError(f"{cmd} failed ({p.returncode}):\n{p.stderr[-3000:]}")
        err = p.stderr
        cut = err.rfind("\tCommand being timed:")
        report, prog_err = err[cut:], err[:cut]
        rss = int(TIME_RE["rss_kb"].search(report).group(1)) / 1024
        cpu = float(TIME_RE["user"].search(report).group(1)) + float(TIME_RE["sys"].search(report).group(1))
        return p.stdout, prog_err, wall, rss, cpu
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    t0 = time.perf_counter()
    p = subprocess.run(cmd, capture_output=True, text=True, env=full_env)
    wall = time.perf_counter() - t0
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    if p.returncode != 0:
        raise RuntimeError(f"{cmd} failed ({p.returncode}):\n{p.stderr[-3000:]}")
    # ru_maxrss is the max over all children so far: an upper bound, noted in the report.
    rss = after.ru_maxrss / 1024
    cpu = (after.ru_utime - before.ru_utime) + (after.ru_stime - before.ru_stime)
    return p.stdout, p.stderr, wall, rss, cpu


def phases(stderr):
    out = {}
    for line in stderr.splitlines():
        parts = line.split()
        if len(parts) == 3 and parts[0] == "phase":
            out[parts[1]] = float(parts[2])
    return out


def summarize(samples):
    # samples: (wall_s, peak_rss_mb, cpu_s)
    walls = [s[0] for s in samples]
    return {
        "median_s": statistics.median(walls),
        "min_s": min(walls),
        "max_s": max(walls),
        "runs": len(walls),
        "rss_mb": max(s[1] for s in samples),
        "cpu_s": statistics.median(s[2] for s in samples),
    }


def bench_pair(name, rust_cmd, go_cmd, runs, rust_env=None, go_env=None):
    """Check identical stdout, then interleave timed runs of both."""
    log(f"== {name}: correctness check")
    r_out, r_err, *_ = run_once(rust_cmd, rust_env)
    g_out, g_err, *_ = run_once(go_cmd, go_env)
    same = r_out == g_out
    if not same:
        log(f"!! {name}: OUTPUT MISMATCH\n--- rust ---\n{r_out[:2000]}\n--- go ---\n{g_out[:2000]}")
    rs, gs = [], []
    rp, gp = {}, {}
    for i in range(runs):
        for cmd, env, acc, ph in ((rust_cmd, rust_env, rs, rp), (go_cmd, go_env, gs, gp)):
            _, err, wall, rss, cpu = run_once(cmd, env)
            acc.append((wall, rss, cpu))
            for k, v in phases(err).items():
                ph.setdefault(k, []).append(v)
        log(f"   run {i + 1}/{runs}: rust {rs[-1][0]:.3f}s  go {gs[-1][0]:.3f}s")
    res = {
        "name": name,
        "output_identical": same,
        "output_sha256": hashlib.sha256(g_out.encode()).hexdigest(),
        "output_head": r_out[:400],
        "rust": summarize(rs) | {"phases": {k: statistics.median(v) for k, v in rp.items()}},
        "go": summarize(gs) | {"phases": {k: statistics.median(v) for k, v in gp.items()}},
    }
    res["ratio"] = res["rust"]["median_s"] / res["go"]["median_s"]
    res["mem_ratio"] = res["rust"]["rss_mb"] / res["go"]["rss_mb"]
    log(f"   {name}: rust {res['rust']['median_s']:.3f}s / go {res['go']['median_s']:.3f}s = "
        f"{res['ratio']:.2f}x   mem {res['rust']['rss_mb']:.0f} / {res['go']['rss_mb']:.0f} MB   "
        f"identical={same}")
    return res


def bench_single(name, cmd, runs, env=None):
    log(f"== {name}")
    out, *_ = run_once(cmd, env)
    s, ph = [], {}
    for i in range(runs):
        _, err, wall, rss, cpu = run_once(cmd, env)
        s.append((wall, rss, cpu))
        for k, v in phases(err).items():
            ph.setdefault(k, []).append(v)
    res = summarize(s) | {"name": name, "stdout": out[:400],
                          "output_sha256": hashlib.sha256(out.encode()).hexdigest(),
                          "phases": {k: statistics.median(v) for k, v in ph.items()}}
    log(f"   {name}: {res['median_s']:.3f}s  {res['rss_mb']:.0f} MB")
    return res


def geomean(xs):
    return math.exp(sum(math.log(x) for x in xs) / len(xs))


# --------------------------------------------------------------------------- main


def machine_info():
    info = {"python": platform.python_version(), "platform": platform.platform()}
    try:
        for line in open("/proc/cpuinfo"):
            if line.startswith("model name"):
                info["cpu"] = line.split(":", 1)[1].strip()
                break
    except OSError:
        pass
    info["logical_cpus"] = os.cpu_count()
    for tool, args in (("rustc", ["--version"]), ("go", ["version"])):
        try:
            info[tool] = subprocess.run([tool] + args, capture_output=True, text=True).stdout.strip()
        except OSError:
            pass
    info["loadavg_at_start"] = os.getloadavg()
    info["peak_rss_source"] = "/usr/bin/time -v" if GNU_TIME else "resource.getrusage (upper bound)"
    return info


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=7)
    ap.add_argument("--only", default="")
    ap.add_argument("--skip-extras", action="store_true")
    ap.add_argument("--no-build", action="store_true")
    args = ap.parse_args()
    if args.runs < 5:
        log("note: fewer than 5 runs requested; the report needs at least 5")
    only = set(filter(None, args.only.split(",")))

    def want(k):
        return not only or k in only

    if not args.no_build:
        build()
    generate()
    os.makedirs(RESULTS, exist_ok=True)
    R = lambda b: os.path.join(RBIN, b)
    G = lambda b: os.path.join(BIN, "go_" + b)
    d = lambda f: os.path.join(DATA, f)
    n, rounds = str(SIZES["par_n"]), str(SIZES["par_rounds"])

    results = {"machine": machine_info(), "sizes": SIZES, "main": [], "extras": {}}
    main_progs = [
        ("binary-trees", "trees", [R("binary_trees"), str(SIZES["trees_depth"])],
         [G("binarytrees"), str(SIZES["trees_depth"])]),
        ("k-nucleotide", "knucleotide", [R("knucleotide"), d("fasta.txt")],
         [G("knucleotide"), d("fasta.txt")]),
        ("csv-groupby (place)", "csv", [R("csv_groupby"), d("sales.csv"), "place"],
         [G("csvgroupby"), d("sales.csv")]),
        ("json-decode", "json", [R("json_decode"), d("records.json")],
         [G("jsondecode"), d("records.json")]),
        ("parallel-read (scope-borrow)", "par", [R("par_read"), "glass", n, rounds],
         [G("parread"), n, rounds]),
    ]
    for name, key, rc, gc in main_progs:
        if want(key):
            results["main"].append(bench_pair(name, rc, gc, args.runs) | {"key": key})

    if not args.skip_extras:
        ex = results["extras"]
        if want("csv"):
            ex["csv_update"] = bench_pair("csv-groupby (update)", [R("csv_groupby"), d("sales.csv"), "update"],
                                          [G("csvgroupby"), d("sales.csv")], args.runs)
            trap = []
            for k in NAIVE_SIZES:
                f = d(f"sales_{k}.csv")
                place = bench_single(f"csv place {k}", [R("csv_groupby"), f, "place"], 5)
                naive = bench_single(f"csv naive {k}", [R("csv_groupby"), f, "naive"], 5)
                gor = bench_single(f"csv go {k}", [G("csvgroupby"), f], 5)
                trap.append({"rows": k, "place": place, "naive": naive, "go": gor})
            ex["csv_naive_trap"] = trap
        if want("par"):
            ex["par_lean"] = bench_pair("parallel-read (Lean-style)", [R("par_read"), "lean", n, rounds],
                                        [G("parread"), n, rounds], args.runs)

        # Sensitivity: the same model under the allocator Glass plans and with final drops
        # skipped. Ratios are against the Go medians of the main table.
        F = lambda b: os.path.join(RBIN_FAST, b)
        sens = ex.setdefault("sensitivity", {})
        go_median = {r["key"]: r["go"]["median_s"] for r in results["main"]}
        go_mem = {r["key"]: r["go"]["rss_mb"] for r in results["main"]}
        go_sha = {r["key"]: r["output_sha256"] for r in results["main"]}
        for name, key, rc, _ in main_progs:
            if key not in go_median:
                continue
            exe = rc[0].rsplit("/", 1)[1]
            fc = [F(exe)] + rc[1:]
            sc = [os.path.join(RBIN_SSO, exe)] + rc[1:]
            sfc = [os.path.join(RBIN_SSO_FAST, exe)] + rc[1:]
            configs = [
                ("glibc tuned", rc, {"GLIBC_TUNABLES": GLIBC_TUNED}),
                ("mimalloc stand-in", fc, None),
                ("mimalloc stand-in + skip final drops", fc, {"GLASS_SPIKE_EXIT_FAST": "1"}),
                ("SSO (glibc)", sc, None),
                ("SSO + mimalloc stand-in", sfc, None),
            ]
            if key == "knucleotide":
                configs += [("view lookup (glibc)", rc + ["view"], None),
                            ("view lookup + mimalloc stand-in", fc + ["view"], None)]
            # The configuration the proposed ADRs ask for: mimalloc-class allocator, small
            # strings inline, and (k-nucleotide) lookups that don't materialize a slice key.
            proposed = sfc + (["view"] if key == "knucleotide" else [])
            configs.append((PROPOSED, proposed, None))
            if key == "json":
                gv2 = bench_single("json-decode [Go, GOEXPERIMENT=jsonv2]", [G("jsondecode_v2"), d("records.json")], 5)
                gv2["ratio_vs_go"] = results["main"][[r["key"] for r in results["main"]].index("json")]["rust"]["median_s"] / gv2["median_s"]
                gv2["mem_ratio_vs_go"] = 1.0
                gv2["note"] = "ratio_vs_go here is Rust-model main median / this Go median"
                sens.setdefault(key, {})["Go json v2 engine (ratio = Rust model / this)"] = gv2
            for cname, cmd, env in configs:
                r = bench_single(f"{name} [{cname}]", cmd, 5, env)
                r["output_identical_to_go"] = r["output_sha256"] == go_sha[key]
                if not r["output_identical_to_go"]:
                    log(f"!! {name} [{cname}]: OUTPUT DIFFERS FROM GO")
                r["ratio_vs_go"] = r["median_s"] / go_median[key]
                r["mem_ratio_vs_go"] = r["rss_mb"] / go_mem[key]
                sens.setdefault(key, {})[cname] = r

    sens = results["extras"].get("sensitivity", {})
    if not only and all(PROPOSED in sens.get(r["key"], {}) for r in results["main"]):
        pr = [sens[r["key"]][PROPOSED]["ratio_vs_go"] for r in results["main"]]
        pm = [sens[r["key"]][PROPOSED]["mem_ratio_vs_go"] for r in results["main"]]
        results["proposed_geomean_time_ratio"] = geomean(pr)
        results["proposed_worst_ratio"] = max(pr)
        results["proposed_geomean_mem_ratio"] = geomean(pm)
    if not only:
        ratios = [r["ratio"] for r in results["main"]]
        mems = [r["mem_ratio"] for r in results["main"]]
        results["geomean_time_ratio"] = geomean(ratios)
        results["geomean_mem_ratio"] = geomean(mems)
        results["worst_ratio"] = max(ratios)
    out = os.path.join(RESULTS, "results.json" if not only else f"results-{'-'.join(sorted(only))}.json")
    with open(out, "w") as f:
        json.dump(results, f, indent=2)
    write_table(results, out.replace(".json", ".md"))
    log(f"== wrote {out}")


def write_table(results, path):
    lines = ["| Program | Rust model (s) | Go (s) | Ratio | Rust peak MB | Go peak MB | Mem ratio | Rust CPU (s) | Go CPU (s) | Same output |",
             "|---|---:|---:|---:|---:|---:|---:|---:|---:|:---:|"]
    rows = list(results["main"])
    for k in ("csv_update", "par_lean"):
        if k in results["extras"]:
            rows.append(results["extras"][k])
    for r in rows:
        lines.append(f"| {r['name']} | {r['rust']['median_s']:.3f} | {r['go']['median_s']:.3f} | "
                     f"{r['ratio']:.2f} | {r['rust']['rss_mb']:.0f} | {r['go']['rss_mb']:.0f} | "
                     f"{r['mem_ratio']:.2f} | {r['rust']['cpu_s']:.2f} | {r['go']['cpu_s']:.2f} | "
                     f"{'yes' if r['output_identical'] else 'NO'} |")
    if "geomean_time_ratio" in results:
        lines.append("")
        lines.append(f"Geometric mean time ratio (main five): {results['geomean_time_ratio']:.3f}; "
                     f"worst: {results['worst_ratio']:.2f}; "
                     f"geometric mean memory ratio: {results['geomean_mem_ratio']:.3f}")
    if "proposed_geomean_time_ratio" in results:
        lines.append(f"Proposed configuration: geometric mean time ratio {results['proposed_geomean_time_ratio']:.3f}; "
                     f"worst: {results['proposed_worst_ratio']:.2f}; "
                     f"geometric mean memory ratio: {results['proposed_geomean_mem_ratio']:.3f}")
    sens = results["extras"].get("sensitivity")
    if sens:
        lines += ["", "| Program | Variant | Rust model (s) | Ratio vs Go | Peak MB | Mem ratio vs Go |",
                  "|---|---|---:|---:|---:|---:|"]
        for key, cfgs in sens.items():
            for cname, r in cfgs.items():
                lines.append(f"| {key} | {cname} | {r['median_s']:.3f} | {r['ratio_vs_go']:.2f} | "
                             f"{r['rss_mb']:.0f} | {r['mem_ratio_vs_go']:.2f} |")
    trap = results["extras"].get("csv_naive_trap")
    if trap:
        lines += ["", "| Rows | place (s) | naive (s) | Go (s) | naive / place |", "|---:|---:|---:|---:|---:|"]
        for t in trap:
            lines.append(f"| {t['rows']} | {t['place']['median_s']:.3f} | {t['naive']['median_s']:.3f} | "
                         f"{t['go']['median_s']:.3f} | {t['naive']['median_s'] / t['place']['median_s']:.1f} |")
    with open(path, "w") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))


if __name__ == "__main__":
    main()
