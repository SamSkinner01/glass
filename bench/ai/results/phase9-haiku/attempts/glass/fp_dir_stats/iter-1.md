```glass path=src/solution.gls
use std.fs

/// How many files have one extension, and their total size in bytes.
pub struct ExtStat {
    ext: String,
    files: Int,
    bytes: Int,
}

/// Why the directory couldn't be scanned.
pub enum ScanError {
    NotADirectory(path: String),
    Unreadable(path: String),
}

fn extension_of(name: String) -> String {
    let parts = name.split(".")
    if parts.len() < 2 {
        return ""
    }
    if parts.len() == 2 && parts[0].is_empty() {
        return ""
    }
    parts.last().unwrap_or("").to_lower()
}

/// Statistics per extension for every file below `dir`, largest total first.
pub fn extension_stats(dir: String) -> Result[List[ExtStat], ScanError] uses fs {
    if !fs.is_dir(dir) {
        return Err(ScanError.NotADirectory(path: dir))
    }
    let paths = fs.walk(dir).map_err(fn(_) => ScanError.Unreadable(path: dir))?
    var counts: Map[String, Int] = [:]
    var sizes: Map[String, Int] = [:]
    for path in paths {
        let name = path.split("/").last().unwrap_or(path)
        let ext = extension_of(name)
        let data = fs.read_bytes(path).map_err(fn(_) => ScanError.Unreadable(path: path))?
        counts[ext] = counts.get(ext).unwrap_or(0) + 1
        sizes[ext] = sizes.get(ext).unwrap_or(0) + data.len()
    }
    var stats: List[ExtStat] = []
    for ext in counts.keys() {
        stats.push(ExtStat { ext: ext, files: counts[ext], bytes: sizes[ext] })
    }
    Ok(stats.sorted_by(fn(s) => (-s.bytes, s.ext)))
}
```
