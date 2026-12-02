#!/usr/bin/env bash
# Compile-speed targets (PROMPT.md §10.2, objective 2), measured on a ~10,000-line package:
#   glass check            < 0.5 s
#   glass test (VM) starts < 1 s   (measured as `glass test --filter` matching nothing:
#                                   parse + check + lower, everything before the first test)
# The package is 12 copies of every program in examples/, as separate modules.
# Usage: bench/compile/run.sh [path/to/glass]   (default: target/release/glass)
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
glass="$(realpath "${1:-$root/target/release/glass}")"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/src"
printf '[package]\nname = "big"\nlanguage = "0.1"\n' > "$work/glass.toml"
printf 'fn main() uses io {\n    print("big")\n}\n' > "$work/src/main.gls"
for i in $(seq 1 12); do
  for f in "$root"/examples/*.gls; do
    sed 's/^pub fn main(/pub fn demo(/; s/^fn main(/fn demo(/' "$f" > "$work/src/$(basename "$f" .gls)_$i.gls"
  done
done
lines=$(cat "$work"/src/*.gls | wc -l)
files=$(ls "$work"/src/*.gls | wc -l)
cd "$work"
"$glass" check >/dev/null
echo "package: $files files, $lines lines"
hyperfine -N -w 3 -r 20 --export-markdown "$work/check.md" "$glass check" >/dev/null
hyperfine -N -w 3 -r 20 --export-markdown "$work/start.md" "$glass test --filter no_test_has_this_name" >/dev/null
tail -n +3 "$work/check.md"
tail -n +3 "$work/start.md"
