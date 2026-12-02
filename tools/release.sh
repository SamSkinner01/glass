#!/usr/bin/env bash
# Builds the Linux x86-64 release archive of Glass from a git ref, in a container, and
# checks it on a machine without LLVM (ADR-258).
#
#   tools/release.sh v0.2.1          # writes dist/glass-0.2.1-x86_64-linux.tar.gz and SHA256SUMS
#
# Then publish it with:
#   gh release create v0.2.1 dist/glass-0.2.1-x86_64-linux.tar.gz dist/SHA256SUMS --notes-file ...
#
# It runs here, not in GitHub Actions, so releases cost no Actions minutes.
#
# - The build runs in Ubuntu 22.04, so the binary needs glibc 2.35 or newer: Ubuntu 22.04,
#   Debian 12, Fedora 36, RHEL 10 and later.
# - LLVM 22 comes from apt.llvm.org and is linked statically (GLASS_LLVM_STATIC=1), so the
#   binary needs no LLVM. It needs `cc` to link the programs it builds natively, as any
#   Glass install does.
# - The source is `git archive` of the ref, so the archive matches the tag exactly.
# - Podman or Docker. The cargo registry and target directory are kept in volumes, so a
#   second run is quick.
set -euo pipefail

ref=${1:?usage: tools/release.sh REF (a tag such as v0.2.1)}
root=$(git rev-parse --show-toplevel)
cd "$root"
engine=$(command -v podman || command -v docker || true)
[ -n "$engine" ] || { echo "release.sh: needs podman or docker" >&2; exit 1; }

version=$(git show "$ref:Cargo.toml" | sed -n 's/^version = "\(.*\)"/\1/p' | head -1)
[ -n "$version" ] || { echo "release.sh: no version in $ref:Cargo.toml" >&2; exit 1; }
name="glass-$version-x86_64-linux"
dist="$root/dist"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$dist" "$work/src" "$work/out"
git archive "$ref" | tar -x -C "$work/src"

# ---- build, in Ubuntu 22.04 -------------------------------------------------------------
cat > "$work/build.sh" <<'EOF'
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends ca-certificates curl gnupg build-essential git \
    zlib1g-dev libzstd-dev libxml2-dev libffi-dev libncurses-dev >/dev/null
curl -fsSL https://apt.llvm.org/llvm-snapshot.gpg.key > /etc/apt/trusted.gpg.d/apt.llvm.org.asc
echo "deb http://apt.llvm.org/jammy/ llvm-toolchain-jammy-22 main" > /etc/apt/sources.list.d/llvm.list
apt-get update -qq
apt-get install -y -qq --no-install-recommends llvm-22-dev >/dev/null
# Rust lives in the glass-release-cargo volume, toolchains included.
export CARGO_HOME=/root/.cargo RUSTUP_HOME=/root/.cargo/rustup PATH=/root/.cargo/bin:$PATH
if ! rustup run stable cargo --version >/dev/null 2>&1; then
    curl -fsSL https://sh.rustup.rs | sh -s -- -y -q --profile minimal --default-toolchain stable --no-modify-path
fi
rustup update --no-self-update stable >/dev/null 2>&1
rustup default stable >/dev/null
cd /src
export LLVM_CONFIG=/usr/lib/llvm-22/bin/llvm-config GLASS_LLVM_STATIC=1 CARGO_TARGET_DIR=/target
cargo fetch --locked -q
cargo build --release --locked -q -p glass_cli
# The runtime glass_codegen's build script built (newest first; Cargo's layout varies by version).
rt=$(ls -t $(find /target/release/build -path '*/out/rt/release/libglass_rt_native.a') | head -1)
mkdir -p /out/pkg/bin /out/pkg/lib/glass
cp /target/release/glass /out/pkg/bin/
strip /out/pkg/bin/glass
cp "$rt" /out/pkg/lib/glass/
cp LICENSE README.md CHANGELOG.md /out/pkg/
/out/pkg/bin/glass --version
EOF
echo "building $name in Ubuntu 22.04 (first run: about 10 minutes)"
"$engine" run --rm \
    -v "$work/src:/src:Z" -v "$work/out:/out:Z" -v "$work/build.sh:/build.sh:ro,Z" \
    -v glass-release-cargo:/root/.cargo -v glass-release-target:/target \
    docker.io/library/ubuntu:22.04 bash /build.sh

# ---- check, in Debian 12 with only a C compiler -----------------------------------------
cat > "$work/check.sh" <<'EOF'
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq && apt-get install -y -qq --no-install-recommends gcc libc6-dev >/dev/null
export PATH=/pkg/bin:$PATH
cd "$(mktemp -d)"
glass --version
glass new hello >/dev/null && cd hello
glass run src/main.gls
glass test >/dev/null
glass build --release -o hello-native src/main.gls >/dev/null && ./hello-native
glass spec | head -1
EOF
echo "checking it in Debian 12 without LLVM"
"$engine" run --rm -v "$work/out/pkg:/pkg:ro,Z" -v "$work/check.sh:/check.sh:ro,Z" \
    docker.io/library/debian:12 bash /check.sh

# ---- archive -----------------------------------------------------------------------------
rm -rf "${work:?}/$name"
mv "$work/out/pkg" "$work/$name"
tar -C "$work" -czf "$dist/$name.tar.gz" --owner=0 --group=0 "$name"
(cd "$dist" && sha256sum "$name.tar.gz" > SHA256SUMS)
echo "wrote $dist/$name.tar.gz"
cat "$dist/SHA256SUMS"
