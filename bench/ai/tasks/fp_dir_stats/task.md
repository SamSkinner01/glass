# File statistics per extension

Write the Glass module `src/solution.gls`. It walks a directory tree and reports, for each file extension, how many files have it and how many bytes they hold.

## What to implement

```glass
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

/// Statistics per extension for every file below `dir`, largest total first.
pub fn extension_stats(dir: String) -> Result[List[ExtStat], ScanError] uses fs
```

## Rules

- Count every file in `dir` and in all of its subdirectories, at any depth, exactly once. Directories themselves aren't counted. Hidden files (names starting with `.`) count like any other file.
- The **extension** of a file depends only on its name (the last path component). Find the last `.` in the name. If there is none, or it is the first character of the name, the extension is `""`. Otherwise the extension is everything after that `.`, in lowercase. Examples: `a.TXT` → `"txt"`, `archive.tar.gz` → `"gz"`, `README` → `""`, `.bashrc` → `""`, `.config.json` → `"json"`, `notes.` → `""`.
- For each extension that occurs, `files` is the number of files with it and `bytes` is the sum of their sizes in bytes (not characters). Empty files count, with 0 bytes.
- Order the result by `bytes`, largest first; break ties by `ext` in ascending string order. An empty tree gives `Ok([])`.

## Errors

- `NotADirectory(path)`: `dir` doesn't exist or isn't a directory. `path` is `dir` as given.
- `Unreadable(path)`: a directory inside the tree can't be listed or a file can't be read. (The tests don't check this case.)

## Capabilities

The function uses `fs`. The tests build their directory trees in a scratch directory and pass relative paths such as `"proj"`, with no trailing `/`.
