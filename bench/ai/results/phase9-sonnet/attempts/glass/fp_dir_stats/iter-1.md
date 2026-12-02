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

fn collect(dir: String) -> Result[List[String], ScanError] uses fs {
    let names = fs.list_dir(dir).map_err(fn(_) => ScanError.Unreadable(path: dir))?
    var files: List[String] = []
    for name in names {
        let path = "${dir}/${name}"
        if fs.is_dir(path) {
            files = files + collect(path)?
        } else {
            files.push(path)
        }
    }
    Ok(files)
}

fn extension(name: String) -> String {
    let chars = name.chars()
    var i = chars.len() - 1
    while i >= 1 {
        if chars[i] == '.' {
            return name.slice(start: i + 1, end: name.len()).to_lower()
        }
        i -= 1
    }
    ""
}

/// Statistics per extension for every file below `dir`, largest total first.
pub fn extension_stats(dir: String) -> Result[List[ExtStat], ScanError] uses fs {
    if !fs.is_dir(dir) {
        return Err(ScanError.NotADirectory(path: dir))
    }
    let files = collect(dir)?
    var stats: Map[String, ExtStat] = [:]
    for path in files {
        let size = fs.read_bytes(path).map_err(fn(_) => ScanError.Unreadable(path: path))?.len()
        let name = path.split("/").last().unwrap_or(path)
        let ext = extension(name)
        let fresh = ExtStat { ext: ext, files: 0, bytes: 0 }
        stats.update(key: ext, default: fresh, fn(s) => ExtStat { ext: s.ext, files: s.files + 1, bytes: s.bytes + size })
    }
    Ok(stats.values().sorted_by(fn(s) => (-s.bytes, s.ext)))
}
```
