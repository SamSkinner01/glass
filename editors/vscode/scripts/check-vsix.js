// Fails if the committed glass-<version>.vsix differs from a fresh build.
// Usage: npm run check-vsix   (works offline; needs `unzip`)
// Fix:   npm run package      (then commit the new .vsix)
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

const root = path.join(__dirname, '..');
const version = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8')).version;
const committed = path.join(root, `glass-${version}.vsix`);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'glass-vsix-'));
const fresh = path.join(tmp, 'fresh.vsix');

// name -> CRC-32 of the uncompressed content (zip timestamps differ between builds).
function entries(file) {
  const out = execFileSync('unzip', ['-v', file], { encoding: 'utf8', maxBuffer: 1 << 26 });
  const map = new Map();
  for (const line of out.split('\n')) {
    const m = line.match(/^\s*\d+\s+\S+\s+\d+\s+\S+\s+\S+\s+\S+\s+([0-9a-f]{8})\s+(.+)$/);
    if (m) map.set(m[2], m[1]);
  }
  return map;
}

try {
  execFileSync('npm', ['run', 'compile'], { cwd: root, stdio: 'ignore' });
  execFileSync('npx', ['--no-install', 'vsce', 'package', '--skip-license', '--allow-missing-repository', '-o', fresh],
    { cwd: root, stdio: 'ignore' });
  const a = entries(committed);
  const b = entries(fresh);
  const diffs = [];
  for (const [name, crc] of b) if (!a.has(name)) diffs.push(`missing from committed .vsix: ${name}`); else if (a.get(name) !== crc) diffs.push(`differs: ${name}`);
  for (const name of a.keys()) if (!b.has(name)) diffs.push(`not in a fresh build: ${name}`);
  if (diffs.length) {
    console.error(`${path.basename(committed)} is stale:\n  ${diffs.join('\n  ')}\nRun \`npm run package\` in editors/vscode and commit the result.`);
    process.exit(1);
  }
  console.log(`${path.basename(committed)} matches a fresh build (${b.size} files)`);
} finally {
  fs.rmSync(tmp, { recursive: true, force: true });
}
