#!/usr/bin/env python3
"""Writes the first-round prompts for stand-in models that reply outside the harness.

    python3 bench/ai/tools/standin_prompts.py --tasks 'alg_*' --out DIR

For each task and language, writes `DIR/<lang>/<task>/prompt-1.md`: the exact first user
message the harness would send (`first_prompt` in bench/ai/run). Writes the Glass system
prompt, the output of `glass spec`, to `DIR/SYSTEM_PROMPT.md`. Python has no system prompt.

A stand-in reads only those files and writes its reply to `iter-1.md` next to the prompt.
`bench/ai/run --score-dir DIR` scores the replies and writes `feedback-N.md` for each
failing round. The stand-in answers that with `iter-(N+1).md`, and the cycle repeats.
"""
import argparse
import importlib.machinery
import importlib.util
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
loader = importlib.machinery.SourceFileLoader("bench_run", str(HERE.parent / "run"))
spec = importlib.util.spec_from_loader("bench_run", loader)
bench = importlib.util.module_from_spec(spec)
loader.exec_module(bench)


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--tasks", required=True, help="task ids, comma-separated globs")
    ap.add_argument("--out", required=True)
    ap.add_argument("--lang", choices=["glass", "python", "both"], default="both")
    ap.add_argument("--glass", default=str(HERE.parents[2] / "target/release/glass"))
    args = ap.parse_args()
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    spec_text = subprocess.run([args.glass, "spec"], check=True, capture_output=True, text=True).stdout
    (out / "SYSTEM_PROMPT.md").write_text(spec_text, encoding="utf-8")
    langs = ["glass", "python"] if args.lang == "both" else [args.lang]
    for task in bench.load_tasks(args.tasks):
        for lang in langs:
            d = out / lang / task.id
            d.mkdir(parents=True, exist_ok=True)
            (d / "prompt-1.md").write_text(bench.first_prompt(lang, task), encoding="utf-8")
            print(d / "prompt-1.md")


if __name__ == "__main__":
    main()
