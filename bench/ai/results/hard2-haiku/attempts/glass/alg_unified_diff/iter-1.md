```glass path=src/linediff.gls
/// One step of an edit script.
pub enum Edit {
    Keep(line: String),
    Delete(line: String),
    Insert(line: String),
}

/// Why a patch couldn't be applied. Patch lines, hunks and text lines are numbered from 1.
pub enum PatchError {
    BadHeader(line: Int),
    BadLine(line: Int),
    BadCount(hunk: Int),
    BadRange(hunk: Int),
    Mismatch(hunk: Int, line: Int),
}

/// The best script found for a middle part, with the totals the rules compare.
struct Best {
    keeps: Int,
    hunks: Int,
    changes: Int,
    script: List[Edit],
}

/// A hunk as a patch gives it: its ranges, its body and its number in the patch.
struct PHunk {
    number: Int,
    old_start: Int,
    old_count: Int,
    new_start: Int,
    new_count: Int,
    edits: List[Edit],
}

/// A file section of a patch.
struct Section {
    name: String,
    hunks: List[PHunk],
}

/// The lines of a text. Each keeps its `\n`, and a last line may have none.
fn split_lines(text: String) -> List[String] {
    var out: List[String] = []
    var cur = ""
    for c in text.chars() {
        cur = cur + "${c}"
        if c == '\n' {
            out.push(cur)
            cur = ""
        }
    }
    if !cur.is_empty() {
        out.push(cur)
    }
    out
}

fn strip_newline(line: String) -> String {
    if line.ends_with("\n") { line.slice(start: 0, end: line.len() - 1) } else { line }
}

fn is_keep(e: Edit) -> Bool {
    match e {
        Edit.Keep(..) => true,
        Edit.Delete(..) | Edit.Insert(..) => false,
    }
}

fn is_old(e: Edit) -> Bool {
    match e {
        Edit.Keep(..) | Edit.Delete(..) => true,
        Edit.Insert(..) => false,
    }
}

fn is_new(e: Edit) -> Bool {
    match e {
        Edit.Keep(..) | Edit.Insert(..) => true,
        Edit.Delete(..) => false,
    }
}

fn line_of(e: Edit) -> String {
    match e {
        Edit.Keep(line) => line,
        Edit.Delete(line) => line,
        Edit.Insert(line) => line,
    }
}

fn kind_rank(e: Edit) -> Int {
    match e {
        Edit.Keep(..) => 0,
        Edit.Delete(..) => 1,
        Edit.Insert(..) => 2,
    }
}

/// Whether `x` is better than `y`: more keeps, then fewer hunks, then fewer changes, then the
/// earlier script in kind order.
fn better(x: Best, y: Best) -> Bool {
    if x.keeps != y.keeps {
        return x.keeps > y.keeps
    }
    if x.hunks != y.hunks {
        return x.hunks < y.hunks
    }
    if x.changes != y.changes {
        return x.changes < y.changes
    }
    for k in 0..x.script.len().min(y.script.len()) {
        let rx = kind_rank(x.script[k])
        let ry = kind_rank(y.script[k])
        if rx != ry {
            return rx < ry
        }
    }
    false
}

fn keep_best(found: Option[Best], cand: Best) -> Option[Best] {
    match found {
        None => Some(cand),
        Some(f) => if better(x: cand, y: f) { Some(cand) } else { Some(f) },
    }
}

/// The DP state: -2 while inside a change, -1 before any change, otherwise the number of Keeps
/// since the last change ended, capped at `cap` (a gap of `cap` or more never joins hunks).
fn state_key(i: Int, j: Int, st: Int) -> String {
    "${i}:${j}:${st}"
}

fn keep_state(st: Int, cap: Int) -> Int {
    if st == -2 {
        1
    } else if st == -1 {
        -1
    } else {
        (st + 1).min(cap)
    }
}

/// What starting a non-Keep edit in state `st` adds to the changes and to the hunks.
fn change_cost(st: Int, cap: Int) -> (Int, Int) {
    if st == -2 {
        (0, 0)
    } else if st == -1 || st == cap {
        (1, 1)
    } else {
        (1, 0)
    }
}

/// The best script for the suffixes `a[i..]` and `b[j..]` when the previous edit has state `st`.
fn best_at(
    a: List[String],
    b: List[String],
    i: Int,
    j: Int,
    st: Int,
    cap: Int,
    table: Map[String, Best],
) -> Best {
    let n = a.len()
    let m = b.len()
    if i == n && j == m {
        return Best { keeps: 0, hunks: 0, changes: 0, script: [] }
    }
    var found: Option[Best] = None
    if i < n && j < m && a[i] == b[j] {
        let r = table[state_key(i: i + 1, j: j + 1, st: keep_state(st: st, cap: cap))]
        found = Some(Best {
            keeps: r.keeps + 1,
            hunks: r.hunks,
            changes: r.changes,
            script: [Edit.Keep(line: a[i])] + r.script,
        })
    }
    if i < n {
        let (cadd, hadd) = change_cost(st: st, cap: cap)
        let r = table[state_key(i: i + 1, j: j, st: -2)]
        found = keep_best(found, Best {
            keeps: r.keeps,
            hunks: r.hunks + hadd,
            changes: r.changes + cadd,
            script: [Edit.Delete(line: a[i])] + r.script,
        })
    }
    if j < m {
        let (cadd, hadd) = change_cost(st: st, cap: cap)
        let r = table[state_key(i: i, j: j + 1, st: -2)]
        found = keep_best(found, Best {
            keeps: r.keeps,
            hunks: r.hunks + hadd,
            changes: r.changes + cadd,
            script: [Edit.Insert(line: b[j])] + r.script,
        })
    }
    match found {
        Some(best) => best,
        None => panic("no script for a non-empty suffix"),
    }
}

/// The middle script: most keeps, then fewest hunks for `context`, then fewest changes, then kind
/// order. A context at least as large as both texts never breaks a hunk, so it ignores hunks.
fn middle_script(a: List[String], b: List[String], context: Int) -> List[Edit] {
    let n = a.len()
    let m = b.len()
    let cap = (2 * context + 1).min(n + m + 1)
    let states = [-2, -1] + (0..=cap).to_list()
    var table: Map[String, Best] = [:]
    var i = n
    while i >= 0 {
        var j = m
        while j >= 0 {
            for st in states {
                let best = best_at(
                    a: a,
                    b: b,
                    i: i,
                    j: j,
                    st: st,
                    cap: cap,
                    table: table,
                )
                table[state_key(i: i, j: j, st: st)] = best
            }
            j -= 1
        }
        i -= 1
    }
    table[state_key(i: 0, j: 0, st: -1)].script
}

/// The whole edit script: the common prefix, the middle script, then the common suffix.
fn script_for(a: List[String], b: List[String], context: Int) -> List[Edit] {
    let n = a.len()
    let m = b.len()
    var p = 0
    while p < n && p < m && a[p] == b[p] {
        p += 1
    }
    var s = 0
    while s < n - p && s < m - p && a[n - 1 - s] == b[m - 1 - s] {
        s += 1
    }
    var out: List[Edit] = []
    for line in a.slice(start: 0, end: p) {
        out.push(Edit.Keep(line: line))
    }
    let middle = middle_script(
        a: a.slice(start: p, end: n - s),
        b: b.slice(start: p, end: m - s),
        context: context,
    )
    out = out + middle
    for line in a.slice(start: n - s, end: n) {
        out.push(Edit.Keep(line: line))
    }
    out
}

/// The edit script that turns `a` into `b`, as described under "Diffing lines".
pub fn diff_lines(a: List[String], b: List[String]) -> List[Edit] {
    script_for(a: a, b: b, context: a.len() + b.len() + 1)
}

/// The index ranges [lo, hi) of the hunks of `script` for `context`.
fn hunk_ranges(script: List[Edit], context: Int) -> List[(Int, Int)] {
    var changes: List[(Int, Int)] = []
    var k = 0
    while k < script.len() {
        if is_keep(script[k]) {
            k += 1
        } else {
            let start = k
            while k < script.len() && !is_keep(script[k]) {
                k += 1
            }
            changes.push((start, k))
        }
    }
    var ranges: List[(Int, Int)] = []
    var prev_end = -1
    for (start, end) in changes {
        let lo = (start - context).max(0)
        let hi = (end + context).min(script.len())
        // The Keeps between this change and the last one are `start - prev_end`.
        if ranges.len() > 0 && start - prev_end <= 2 * context {
            let last = ranges.len() - 1
            ranges[last] = (ranges[last].0, hi)
        } else {
            ranges.push((lo, hi))
        }
        prev_end = end
    }
    ranges
}

/// "S,count", "S" for a count of 1, or "before,0" for no lines.
fn range_text(before: Int, count: Int) -> String {
    if count == 0 {
        "${before},0"
    } else if count == 1 {
        "${before + 1}"
    } else {
        "${before + 1},${count}"
    }
}

/// Whether a heading can start with this text: a letter, `_` or `$`.
fn starts_heading(text: String) -> Bool {
    match text.chars().first() {
        Some(c) => (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '_' || c == '$',
        None => false,
    }
}

/// One body line of a hunk: its sign, the line without `\n`, and the newline (or the marker that
/// the text has none).
fn body_line(e: Edit) -> String {
    let (sign, line) = match e {
        Edit.Keep(line) => (" ", line),
        Edit.Delete(line) => ("-", line),
        Edit.Insert(line) => ("+", line),
    }
    if line.ends_with("\n") {
        sign + strip_newline(line) + "\n"
    } else {
        sign + line + "\n\\ No newline at end of file\n"
    }
}

/// The header and body of the hunk made of `script[lo..hi]`.
fn hunk_text(script: List[Edit], lo: Int, hi: Int) -> String {
    var before_old = 0
    var before_new = 0
    for k in 0..lo {
        if is_old(script[k]) {
            before_old += 1
        }
        if is_new(script[k]) {
            before_new += 1
        }
    }
    var old_count = 0
    var new_count = 0
    for k in lo..hi {
        if is_old(script[k]) {
            old_count += 1
        }
        if is_new(script[k]) {
            new_count += 1
        }
    }
    // The heading: the nearest old line before the hunk that can start one.
    var heading: Option[String] = None
    var k = lo
    while k > 0 && heading.is_none() {
        k -= 1
        if is_old(script[k]) {
            let text = strip_newline(line_of(script[k]))
            if starts_heading(text) {
                heading = Some(text.slice(start: 0, end: text.len().min(40)))
            }
        }
    }
    var header = "@@ -${range_text(before: before_old, count: old_count)} +${range_text(before: before_new, count: new_count)} @@"
    match heading {
        Some(h) => header = header + " " + h,
        None => {},
    }
    var out = header + "\n"
    for k in lo..hi {
        out = out + body_line(script[k])
    }
    out
}

/// A unified diff from `old_text` to `new_text`, or "" if they are equal.
pub fn unified(old_name: String, new_name: String, old_text: String, new_text: String, context: Int) -> String {
    if old_text == new_text {
        return ""
    }
    let script = script_for(a: split_lines(old_text), b: split_lines(new_text), context: context)
    var out = "--- ${old_name}\n+++ ${new_name}\n"
    for (lo, hi) in hunk_ranges(script: script, context: context) {
        out = out + hunk_text(script: script, lo: lo, hi: hi)
    }
    out
}

/// The digits of `s`, if it is one or more ASCII digits and nothing else.
fn digits(s: String) -> Option[Int] {
    if s.is_empty() || !s.chars().all(fn(c) => c.is_digit()) {
        return None
    }
    s.parse_int()
}

/// `start,count`, or `start` alone for a count of 1, as (start, count).
fn range_pair(s: String) -> Option[(Int, Int)] {
    let parts = s.split(",")
    if parts.len() == 1 {
        match digits(s) {
            Some(n) => Some((n, 1)),
            None => None,
        }
    } else if parts.len() == 2 {
        match (digits(parts[0]), digits(parts[1])) {
            (Some(st), Some(c)) => Some((st, c)),
            _ => None,
        }
    } else {
        None
    }
}

/// A hunk header `@@ -R +R @@`, with an optional heading after it, as (old range, new range).
fn parse_header(line: String) -> Option[((Int, Int), (Int, Int))] {
    if !line.starts_with("@@ -") {
        return None
    }
    let after = line.slice(start: 4, end: line.len())
    let plus = match after.index_of(" +") {
        Some(k) => k,
        None => return None,
    }
    let rest = after.slice(start: plus + 2, end: after.len())
    let close = match rest.index_of(" @@") {
        Some(k) => k,
        None => return None,
    }
    let tail = rest.slice(start: close + 3, end: rest.len())
    if !(tail.is_empty() || tail.starts_with(" ")) {
        return None
    }
    match (range_pair(after.slice(start: 0, end: plus)), range_pair(rest.slice(start: 0, end: close))) {
        (Some(old), Some(new)) => Some((old, new)),
        _ => None,
    }
}

/// Drops the last edit's newline, for a `\` line that follows it.
fn strip_last(edits: List[Edit]) -> List[Edit] {
    var out = edits
    let last = out.len() - 1
    out[last] = match out[last] {
        Edit.Keep(line) => Edit.Keep(line: strip_newline(line)),
        Edit.Delete(line) => Edit.Delete(line: strip_newline(line)),
        Edit.Insert(line) => Edit.Insert(line: strip_newline(line)),
    }
    out
}

/// Reads a hunk body starting at `lines[at]`, for the given old and new counts. Returns its edits
/// (each with its `\n`) and the index of the line after it.
fn read_body(
    lines: List[String],
    at: Int,
    hunk: Int,
    old_need: Int,
    new_need: Int,
) -> Result[(List[Edit], Int), PatchError] {
    var edits: List[Edit] = []
    var old_have = 0
    var new_have = 0
    var prev_body = false
    var k = at
    while !(old_have == old_need && new_have == new_need) {
        if k >= lines.len() || lines[k].starts_with("@@") {
            return Err(PatchError.BadCount(hunk: hunk))
        }
        let line = lines[k]
        let first = if line.is_empty() { "" } else { line.slice(start: 0, end: 1) }
        let rest = if line.is_empty() { "" } else { line.slice(start: 1, end: line.len()) }
        if first == " " {
            if old_have >= old_need || new_have >= new_need {
                return Err(PatchError.BadCount(hunk: hunk))
            }
            edits.push(Edit.Keep(line: rest + "\n"))
            old_have += 1
            new_have += 1
            prev_body = true
        } else if first == "-" {
            if old_have >= old_need {
                return Err(PatchError.BadCount(hunk: hunk))
            }
            edits.push(Edit.Delete(line: rest + "\n"))
            old_have += 1
            prev_body = true
        } else if first == "+" {
            if new_have >= new_need {
                return Err(PatchError.BadCount(hunk: hunk))
            }
            edits.push(Edit.Insert(line: rest + "\n"))
            new_have += 1
            prev_body = true
        } else if first == "\\" && prev_body {
            edits = strip_last(edits)
            prev_body = false
        } else {
            return Err(PatchError.BadLine(line: k + 1))
        }
        k += 1
    }
    // A `\` line right after a complete body still belongs to it.
    if k < lines.len() && lines[k].starts_with("\\") {
        if !prev_body {
            return Err(PatchError.BadLine(line: k + 1))
        }
        edits = strip_last(edits)
        k += 1
    }
    Ok((edits, k))
}

/// Reads a whole patch into its file sections. Lines and hunks are numbered as the errors say.
fn read_patch(patch: String) -> Result[List[Section], PatchError] {
    var lines: List[String] = []
    for raw in split_lines(patch) {
        lines.push(strip_newline(raw))
    }
    var sections: List[Section] = []
    var at = 0
    var hunk_no = 0
    while at < lines.len() {
        if !lines[at].starts_with("--- ") {
            return Err(PatchError.BadHeader(line: at + 1))
        }
        at += 1
        if at >= lines.len() || !lines[at].starts_with("+++ ") {
            return Err(PatchError.BadHeader(line: at + 1))
        }
        let name = lines[at].slice(start: 4, end: lines[at].len())
        at += 1
        var hunks: List[PHunk] = []
        while at < lines.len() && lines[at].starts_with("@@") {
            let header_line = at + 1
            let (old, new) = match parse_header(lines[at]) {
                Some(pair) => pair,
                None => return Err(PatchError.BadHeader(line: header_line)),
            }
            hunk_no += 1
            let (edits, next) = read_body(
                lines: lines,
                at: at + 1,
                hunk: hunk_no,
                old_need: old.1,
                new_need: new.1,
            )?
            hunks.push(PHunk {
                number: hunk_no,
                old_start: old.0,
                old_count: old.1,
                new_start: new.0,
                new_count: new.1,
                edits: edits,
            })
            at = next
        }
        if hunks.is_empty() {
            return Err(PatchError.BadHeader(line: at + 1))
        }
        sections.push(Section { name: name, hunks: hunks })
    }
    Ok(sections)
}

/// Applies the hunks of one file section to the lines of its text.
fn apply_section(lines: List[String], section: Section) -> Result[String, PatchError] {
    var out = ""
    var cursor = 0
    var end_prev = 1
    var delta = 0
    for h in section.hunks {
        let c = h.old_count
        let n = h.new_count
        let p = if c > 0 { h.old_start } else { h.old_start + 1 }
        if p < end_prev || (c > 0 && h.old_start == 0) || p + c - 1 > lines.len() {
            return Err(PatchError.BadRange(hunk: h.number))
        }
        let want = if n > 0 { p + delta } else { p + delta - 1 }
        if h.new_start != want {
            return Err(PatchError.BadRange(hunk: h.number))
        }
        var idx = p - 1
        for e in h.edits {
            match e {
                Edit.Insert(..) => {},
                Edit.Keep(line) | Edit.Delete(line) => {
                    if lines[idx] != line {
                        return Err(PatchError.Mismatch(hunk: h.number, line: idx + 1))
                    }
                    idx += 1
                },
            }
        }
        for k in cursor..(p - 1) {
            out = out + lines[k]
        }
        for e in h.edits {
            match e {
                Edit.Delete(..) => {},
                Edit.Keep(line) | Edit.Insert(line) => {
                    out = out + line
                },
            }
        }
        cursor = p - 1 + c
        end_prev = p + c
        delta += n - c
    }
    for k in cursor..lines.len() {
        out = out + lines[k]
    }
    Ok(out)
}

/// Applies a unified diff to `files` (file name to text) and returns the files afterwards.
pub fn apply_patch(files: Map[String, String], patch: String) -> Result[Map[String, String], PatchError] {
    if patch == "" {
        return Ok(files)
    }
    let sections = read_patch(patch)?
    var out = files
    for section in sections {
        let text = out.get(section.name).unwrap_or("")
        let result = apply_section(lines: split_lines(text), section: section)?
        out[section.name] = result
    }
    Ok(out)
}

/// The bar of a file: `+` for insertions, then `-` for deletions, scaled when `largest` is over
/// `width`.
fn bar_part(count: Int, largest: Int, width: Int) -> Int {
    if count == 0 {
        0
    } else if largest <= width {
        count
    } else {
        ((2 * count * width + largest) / (2 * largest)).max(1)
    }
}

/// A summary of the files `patch` changes: one line per file, then a total line.
pub fn diffstat(patch: String, width: Int) -> Result[String, PatchError] {
    if patch == "" {
        return Ok("")
    }
    let sections = read_patch(patch)?
    var names: List[String] = []
    var ins: Map[String, Int] = [:]
    var dels: Map[String, Int] = [:]
    for section in sections {
        if !names.contains(section.name) {
            names.push(section.name)
            ins[section.name] = 0
            dels[section.name] = 0
        }
        for h in section.hunks {
            for e in h.edits {
                match e {
                    Edit.Insert(..) => ins[section.name] += 1,
                    Edit.Delete(..) => dels[section.name] += 1,
                    Edit.Keep(..) => {},
                }
            }
        }
    }
    var widest = 0
    var largest = 0
    for name in names {
        widest = widest.max(name.len())
        largest = largest.max(ins[name] + dels[name])
    }
    let digits_of_total = "${largest}".len()
    var out = ""
    for name in names {
        let i = ins[name]
        let d = dels[name]
        let total = i + d
        var line = " " + name.pad_right(width: widest) + " | " + "${total}".pad_left(width: digits_of_total)
        let bar = "+".repeat(bar_part(count: i, largest: largest, width: width))
            + "-".repeat(bar_part(count: d, largest: largest, width: width))
        if bar != "" {
            line = line + " " + bar
        }
        out = out + line + "\n"
    }
    var total_ins = 0
    var total_del = 0
    for name in names {
        total_ins += ins[name]
        total_del += dels[name]
    }
    let count = names.len()
    let file_word = if count == 1 { "file" } else { "files" }
    var summary = " ${count} ${file_word} changed"
    if total_ins != 0 || total_del == 0 {
        let word = if total_ins == 1 { "insertion" } else { "insertions" }
        summary = summary + ", ${total_ins} ${word}(+)"
    }
    if total_del != 0 || total_ins == 0 {
        let word = if total_del == 1 { "deletion" } else { "deletions" }
        summary = summary + ", ${total_del} ${word}(-)"
    }
    Ok(out + summary + "\n")
}
```
