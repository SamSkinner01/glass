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

/// Weight of one hunk in a script's score (a keep weighs SHIFT_KEEP, a change weighs 1).
const SHIFT_HUNK: Int = 1048576

/// Weight of one kept line in a script's score.
const SHIFT_KEEP: Int = 1099511627776

/// One hunk of a patch, as read.
struct Hunk {
    number: Int,
    old_start: Int,
    old_count: Int,
    new_start: Int,
    new_count: Int,
    old_lines: List[String],
    new_lines: List[String],
    inserts: Int,
    deletes: Int,
}

/// One file section of a patch.
struct Section {
    name: String,
    hunks: List[Hunk],
}

fn edit_line(e: Edit) -> String {
    match e {
        Edit.Keep(line) => line,
        Edit.Delete(line) => line,
        Edit.Insert(line) => line,
    }
}

fn edit_kind(e: Edit) -> Int {
    match e {
        Edit.Keep(..) => 0,
        Edit.Delete(..) => 1,
        Edit.Insert(..) => 2,
    }
}

/// The lines of a text: split at every `\n`, each keeping its `\n`.
fn split_lines(text: String) -> List[String] {
    let parts = text.split("\n")
    var out: List[String] = []
    var i = 0
    while i < parts.len() {
        if i + 1 < parts.len() {
            out.push(parts[i] + "\n")
        } else if !parts[i].is_empty() {
            out.push(parts[i])
        }
        i += 1
    }
    out
}

/// The length of a longest common subsequence of `a` and `b`.
fn lcs_len(a: List[String], b: List[String]) -> Int {
    let m = b.len()
    var prev: List[Int] = []
    for _ in 0..=m {
        prev.push(0)
    }
    for x in a {
        var cur: List[Int] = [0]
        for j in 1..=m {
            if x == b[j - 1] {
                cur.push(prev[j - 1] + 1)
            } else {
                cur.push(prev[j].max(cur[j - 1]))
            }
        }
        prev = cur
    }
    prev[m]
}

/// The best script for `a` to `b` (no common prefix or suffix is taken here): most keeps, then
/// (if `use_hunks`) fewest hunks, then fewest changes, then first in kind order.
fn solve(a: List[String], b: List[String], context: Int, use_hunks: Bool) -> List[Edit] {
    let na = a.len()
    let nb = b.len()
    if na == 0 && nb == 0 {
        return []
    }
    var cap = 1
    if use_hunks {
        cap = (2 * context.min(1000000) + 1).min(lcs_len(a: a, b: b) + 1)
    }
    let width = cap + 1
    let total = (na + 1) * (nb + 1) * width
    var score: List[Int] = []
    var pick: List[Int] = []
    for _ in 0..total {
        score.push(0)
        pick.push(0)
    }
    var i = na
    while i >= 0 {
        var j = nb
        while j >= 0 {
            for k in 0..=cap {
                if i == na && j == nb {
                    continue
                }
                let idx = (i * (nb + 1) + j) * width + k
                var best = 0
                var choice = -1
                if i < na && j < nb && a[i] == b[j] {
                    let n1 = ((i + 1) * (nb + 1) + j + 1) * width + (k + 1).min(cap)
                    best = score[n1] + SHIFT_KEEP
                    choice = 0
                }
                var pen = 1
                if k == 0 {
                    pen = 0
                } else if use_hunks && k == cap {
                    pen = SHIFT_HUNK + 1
                }
                if i < na {
                    let n2 = ((i + 1) * (nb + 1) + j) * width
                    let s2 = score[n2] - pen
                    if choice < 0 || s2 > best {
                        best = s2
                        choice = 1
                    }
                }
                if j < nb {
                    let n3 = (i * (nb + 1) + j + 1) * width
                    let s3 = score[n3] - pen
                    if choice < 0 || s3 > best {
                        best = s3
                        choice = 2
                    }
                }
                score[idx] = best
                pick[idx] = choice
            }
            j -= 1
        }
        i -= 1
    }
    var out: List[Edit] = []
    var ci = 0
    var cj = 0
    var ck = cap
    while ci < na || cj < nb {
        let idx = (ci * (nb + 1) + cj) * width + ck
        let ch = pick[idx]
        if ch == 0 {
            out.push(Edit.Keep(line: a[ci]))
            ci += 1
            cj += 1
            ck = (ck + 1).min(cap)
        } else if ch == 1 {
            out.push(Edit.Delete(line: a[ci]))
            ci += 1
            ck = 0
        } else {
            out.push(Edit.Insert(line: b[cj]))
            cj += 1
            ck = 0
        }
    }
    out
}

/// The full script: common prefix, the chosen middle, common suffix.
fn build_script(a: List[String], b: List[String], context: Int, use_hunks: Bool) -> List[Edit] {
    let na = a.len()
    let nb = b.len()
    var p = 0
    while p < na && p < nb && a[p] == b[p] {
        p += 1
    }
    var s = 0
    while s < na - p && s < nb - p && a[na - 1 - s] == b[nb - 1 - s] {
        s += 1
    }
    var out: List[Edit] = []
    for i in 0..p {
        out.push(Edit.Keep(line: a[i]))
    }
    let mid = solve(
        a: a.slice(start: p, end: na - s),
        b: b.slice(start: p, end: nb - s),
        context: context,
        use_hunks: use_hunks,
    )
    out = out + mid
    for i in (na - s)..na {
        out.push(Edit.Keep(line: a[i]))
    }
    out
}

/// The edit script that turns `a` into `b`, as described under "Diffing lines".
pub fn diff_lines(a: List[String], b: List[String]) -> List[Edit] {
    build_script(a: a, b: b, context: 0, use_hunks: false)
}

fn strip_nl(line: String) -> String {
    if line.ends_with("\n") {
        line.slice(start: 0, end: line.len() - 1)
    } else {
        line
    }
}

fn range_text(before: Int, count: Int) -> String {
    if count == 1 {
        "${before + 1}"
    } else if count == 0 {
        "${before},0"
    } else {
        "${before + 1},${count}"
    }
}

fn is_heading_line(line: String) -> Bool {
    if line.is_empty() {
        return false
    }
    let c = line.slice(start: 0, end: 1).chars()[0]
    (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '_' || c == '$'
}

fn cut_heading(line: String) -> String {
    let t = strip_nl(line)
    if t.len() > 40 {
        t.slice(start: 0, end: 40)
    } else {
        t
    }
}

fn render_hunk(
    edits: List[Edit],
    hs: Int,
    he: Int,
    oc: List[Int],
    nc: List[Int],
    old_lines: List[String],
) -> String {
    let old_before = oc[hs]
    let new_before = nc[hs]
    let old_count = oc[he] - old_before
    let new_count = nc[he] - new_before
    let old_range = range_text(before: old_before, count: old_count)
    let new_range = range_text(before: new_before, count: new_count)
    var head = "@@ -${old_range} +${new_range} @@"
    var k = old_before - 1
    while k >= 0 {
        let l = old_lines[k]
        if is_heading_line(l) {
            head = head + " " + cut_heading(l)
            break
        }
        k -= 1
    }
    var body = head + "\n"
    for e in edits.slice(start: hs, end: he) {
        let line = edit_line(e)
        let kind = edit_kind(e)
        let mark = if kind == 0 {
            " "
        } else if kind == 1 {
            "-"
        } else {
            "+"
        }
        body = body + mark + strip_nl(line) + "\n"
        if !line.ends_with("\n") {
            body = body + "\\ No newline at end of file\n"
        }
    }
    body
}

/// A unified diff from `old_text` to `new_text`, or "" if they are equal.
pub fn unified(old_name: String, new_name: String, old_text: String, new_text: String, context: Int) -> String {
    if old_text == new_text {
        return ""
    }
    let a = split_lines(old_text)
    let b = split_lines(new_text)
    let edits = build_script(a: a, b: b, context: context, use_hunks: true)
    let n = edits.len()
    var oc: List[Int] = [0]
    var nc: List[Int] = [0]
    var old_lines: List[String] = []
    for e in edits {
        let kind = edit_kind(e)
        let last_o = oc[oc.len() - 1]
        let last_n = nc[nc.len() - 1]
        if kind != 2 {
            oc.push(last_o + 1)
            old_lines.push(edit_line(e))
        } else {
            oc.push(last_o)
        }
        if kind != 1 {
            nc.push(last_n + 1)
        } else {
            nc.push(last_n)
        }
    }
    var ch_start: List[Int] = []
    var ch_end: List[Int] = []
    var idx = 0
    while idx < n {
        if edit_kind(edits[idx]) != 0 {
            let st = idx
            while idx < n && edit_kind(edits[idx]) != 0 {
                idx += 1
            }
            ch_start.push(st)
            ch_end.push(idx)
        } else {
            idx += 1
        }
    }
    var out = "--- ${old_name}\n+++ ${new_name}\n"
    var m = 0
    while m < ch_start.len() {
        let hs = (ch_start[m] - context).max(0)
        var he = (ch_end[m] + context).min(n)
        var q = m + 1
        while q < ch_start.len() && ch_start[q] - ch_end[q - 1] <= 2 * context {
            he = (ch_end[q] + context).min(n)
            q += 1
        }
        out = out + render_hunk(
            edits: edits,
            hs: hs,
            he: he,
            oc: oc,
            nc: nc,
            old_lines: old_lines,
        )
        m = q
    }
    out
}

/// The lines of a patch, without their `\n`.
fn patch_lines(patch: String) -> List[String] {
    let parts = patch.split("\n")
    if parts.len() > 0 && parts[parts.len() - 1].is_empty() {
        parts.slice(start: 0, end: parts.len() - 1)
    } else {
        parts
    }
}

fn digits_value(s: String) -> Option[Int] {
    if s.is_empty() {
        return None
    }
    for c in s.chars() {
        if !c.is_digit() {
            return None
        }
    }
    s.parse_int()
}

fn parse_range(s: String) -> Option[(Int, Int)] {
    let parts = s.split(",")
    if parts.len() == 1 {
        let st = digits_value(parts[0])?
        Some((st, 1))
    } else if parts.len() == 2 {
        let st = digits_value(parts[0])?
        let ct = digits_value(parts[1])?
        Some((st, ct))
    } else {
        None
    }
}

/// Reads `@@ -R +R @@` with an optional heading: old start, old count, new start, new count.
fn parse_header(l: String) -> Option[(Int, Int, Int, Int)] {
    if !l.starts_with("@@ -") {
        return None
    }
    let rest = l.slice(start: 4, end: l.len())
    let a = rest.index_of(" +")?
    let old_text = rest.slice(start: 0, end: a)
    let after = rest.slice(start: a + 2, end: rest.len())
    let b = after.index_of(" @@")?
    let new_text = after.slice(start: 0, end: b)
    let tail = after.slice(start: b + 3, end: after.len())
    if !(tail.is_empty() || tail.starts_with(" ")) {
        return None
    }
    let (os, oc) = parse_range(old_text)?
    let (ns, nc) = parse_range(new_text)?
    Some((os, oc, ns, nc))
}

fn strip_last(xs: List[String]) -> List[String] {
    var out = xs
    let last = out.len() - 1
    out[last] = strip_nl(out[last])
    out
}

/// A `\` line after a body line of kind `prev` (1 context, 2 `-`, 3 `+`): that line has no `\n`.
fn apply_marker(prev: Int, old_lines: List[String], new_lines: List[String]) -> (List[String], List[String]) {
    var o = old_lines
    var n = new_lines
    if prev == 1 {
        o = strip_last(o)
        n = strip_last(n)
    } else if prev == 2 {
        o = strip_last(o)
    } else {
        n = strip_last(n)
    }
    (o, n)
}

/// Reads a whole patch into its file sections.
fn parse_patch(patch: String) -> Result[List[Section], PatchError] {
    let lines = patch_lines(patch)
    let n = lines.len()
    var sections: List[Section] = []
    var pos = 0
    var hunk_no = 0
    while pos < n {
        if !lines[pos].starts_with("--- ") {
            return Err(PatchError.BadHeader(line: pos + 1))
        }
        if pos + 1 >= n || !lines[pos + 1].starts_with("+++ ") {
            return Err(PatchError.BadHeader(line: pos + 2))
        }
        let plus = lines[pos + 1]
        let name = plus.slice(start: 4, end: plus.len())
        pos += 2
        var hunks: List[Hunk] = []
        var more = true
        while more {
            if pos >= n {
                return Err(PatchError.BadHeader(line: pos + 1))
            }
            let hdr = match parse_header(lines[pos]) {
                Some(h) => h,
                None => return Err(PatchError.BadHeader(line: pos + 1)),
            }
            let (old_start, old_count, new_start, new_count) = hdr
            hunk_no += 1
            pos += 1
            var old_lines: List[String] = []
            var new_lines: List[String] = []
            var have_old = 0
            var have_new = 0
            var inserts = 0
            var deletes = 0
            var prev = 0
            while have_old < old_count || have_new < new_count {
                if pos >= n {
                    return Err(PatchError.BadCount(hunk: hunk_no))
                }
                let l = lines[pos]
                if l.starts_with("@@") {
                    return Err(PatchError.BadCount(hunk: hunk_no))
                }
                if l.is_empty() {
                    return Err(PatchError.BadLine(line: pos + 1))
                }
                let c = l.slice(start: 0, end: 1)
                let rest = l.slice(start: 1, end: l.len()) + "\n"
                if c == " " {
                    if have_old >= old_count || have_new >= new_count {
                        return Err(PatchError.BadCount(hunk: hunk_no))
                    }
                    old_lines.push(rest)
                    new_lines.push(rest)
                    have_old += 1
                    have_new += 1
                    prev = 1
                } else if c == "-" {
                    if have_old >= old_count {
                        return Err(PatchError.BadCount(hunk: hunk_no))
                    }
                    old_lines.push(rest)
                    have_old += 1
                    deletes += 1
                    prev = 2
                } else if c == "+" {
                    if have_new >= new_count {
                        return Err(PatchError.BadCount(hunk: hunk_no))
                    }
                    new_lines.push(rest)
                    have_new += 1
                    inserts += 1
                    prev = 3
                } else if c == "\\" {
                    if prev < 1 || prev > 3 {
                        return Err(PatchError.BadLine(line: pos + 1))
                    }
                    let (o2, n2) = apply_marker(prev: prev, old_lines: old_lines, new_lines: new_lines)
                    old_lines = o2
                    new_lines = n2
                    prev = 4
                } else {
                    return Err(PatchError.BadLine(line: pos + 1))
                }
                pos += 1
            }
            if pos < n && lines[pos].starts_with("\\") {
                if prev < 1 || prev > 3 {
                    return Err(PatchError.BadLine(line: pos + 1))
                }
                let (o3, n3) = apply_marker(prev: prev, old_lines: old_lines, new_lines: new_lines)
                old_lines = o3
                new_lines = n3
                pos += 1
            }
            hunks.push(
                Hunk {
                    number: hunk_no,
                    old_start: old_start,
                    old_count: old_count,
                    new_start: new_start,
                    new_count: new_count,
                    old_lines: old_lines,
                    new_lines: new_lines,
                    inserts: inserts,
                    deletes: deletes,
                },
            )
            if pos >= n || lines[pos].starts_with("--- ") {
                more = false
            } else if !lines[pos].starts_with("@@") {
                return Err(PatchError.BadHeader(line: pos + 1))
            }
        }
        sections.push(Section { name: name, hunks: hunks })
    }
    Ok(sections)
}

/// Applies a unified diff to `files` (file name to text) and returns the files afterwards.
pub fn apply_patch(files: Map[String, String], patch: String) -> Result[Map[String, String], PatchError] {
    let sections = parse_patch(patch)?
    var result = files
    for sec in sections {
        let text = match result.get(sec.name) {
            Some(t) => t,
            None => "",
        }
        let lines = split_lines(text)
        var out: List[String] = []
        var cursor = 0
        var delta = 0
        var earliest = 1
        for h in sec.hunks {
            let c = h.old_count
            let p = if c > 0 { h.old_start } else { h.old_start + 1 }
            if p < earliest || p + c - 1 > lines.len() {
                return Err(PatchError.BadRange(hunk: h.number))
            }
            let want = if h.new_count > 0 { p + delta } else { p + delta - 1 }
            if h.new_start != want {
                return Err(PatchError.BadRange(hunk: h.number))
            }
            for t in 0..c {
                if lines[p - 1 + t] != h.old_lines[t] {
                    return Err(PatchError.Mismatch(hunk: h.number, line: p + t))
                }
            }
            out = out + lines.slice(start: cursor, end: p - 1)
            out = out + h.new_lines
            cursor = p - 1 + c
            earliest = p + c
            delta += h.new_count - c
        }
        out = out + lines.slice(start: cursor, end: lines.len())
        result[sec.name] = out.join("")
    }
    Ok(result)
}

fn scale(x: Int, width: Int, top: Int) -> Int {
    if x == 0 {
        return 0
    }
    let r = (2 * x * width + top) / (2 * top)
    r.max(1)
}

/// A summary of the files `patch` changes, as described under "Patch statistics".
pub fn diffstat(patch: String, width: Int) -> Result[String, PatchError] {
    let sections = parse_patch(patch)?
    if sections.is_empty() {
        return Ok("")
    }
    var names: List[String] = []
    var ins: List[Int] = []
    var dels: List[Int] = []
    for sec in sections {
        if !names.contains(sec.name) {
            names.push(sec.name)
            ins.push(0)
            dels.push(0)
        }
        let slot = names.index_of(sec.name).expect("just added")
        for h in sec.hunks {
            ins[slot] += h.inserts
            dels[slot] += h.deletes
        }
    }
    var max_total = 0
    var max_name = 0
    var sum_ins = 0
    var sum_del = 0
    for i in 0..names.len() {
        max_total = max_total.max(ins[i] + dels[i])
        max_name = max_name.max(names[i].len())
        sum_ins += ins[i]
        sum_del += dels[i]
    }
    let digits = "${max_total}".len()
    var out = ""
    for i in 0..names.len() {
        let total = ins[i] + dels[i]
        var p = ins[i]
        var q = dels[i]
        if max_total > width {
            p = scale(x: p, width: width, top: max_total)
            q = scale(x: q, width: width, top: max_total)
        }
        let bar = "+".repeat(times: p) + "-".repeat(times: q)
        var line = " " + names[i].pad_right(width: max_name) + " | " + "${total}".pad_left(width: digits)
        if !bar.is_empty() {
            line = line + " " + bar
        }
        out = out + line + "\n"
    }
    let file_word = if names.len() == 1 { "file" } else { "files" }
    var summary = " ${names.len()} ${file_word} changed"
    let show_ins = !(sum_ins == 0 && sum_del != 0)
    let show_del = !(sum_del == 0 && sum_ins != 0)
    if show_ins {
        let word = if sum_ins == 1 { "insertion" } else { "insertions" }
        summary = summary + ", ${sum_ins} ${word}(+)"
    }
    if show_del {
        let word = if sum_del == 1 { "deletion" } else { "deletions" }
        summary = summary + ", ${sum_del} ${word}(-)"
    }
    Ok(out + summary + "\n")
}
```
