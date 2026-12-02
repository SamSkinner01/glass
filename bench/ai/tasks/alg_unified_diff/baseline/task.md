# Line diffs and patches

Write the Python module `linediff.py`. It computes the line-by-line differences between two texts, writes them as a unified diff, applies a unified diff, which may change several files, to a set of files, and summarizes what a patch changes.

**The rules below are not those of any existing tool.** GNU diff, git and Python's `difflib` often choose a different set of changed lines (just as short), and they write hunks and read patches in slightly different ways: `difflib.SequenceMatcher` picks other matching lines, and `difflib.unified_diff` uses that matching and writes no headings and no `\ No newline at end of file` lines. So `difflib` is no help here: the tests follow these rules exactly, and where a tool you know disagrees, the rules win.

## What to implement

```python
from dataclasses import dataclass


@dataclass(frozen=True)
class Edit:
    """One step of an edit script. kind is "keep", "delete" or "insert"."""
    kind: str
    line: str


class PatchError(Exception):
    """Why a patch couldn't be applied.

    kind is "bad_header" or "bad_line" (line is a patch line number),
    "bad_count" or "bad_range" (hunk is set),
    or "mismatch" (hunk is set, and line is a line number of the text).
    Patch lines, hunks and text lines are numbered from 1. Unused attributes are None.
    """

    def __init__(self, kind: str, hunk: int | None = None, line: int | None = None):
        super().__init__(kind, hunk, line)
        self.kind = kind
        self.hunk = hunk
        self.line = line


def diff_lines(a: list[str], b: list[str]) -> list[Edit]:
    """The edit script that turns `a` into `b`, as described under "Diffing lines"."""


def unified(old_name: str, new_name: str, old_text: str, new_text: str, context: int) -> str:
    """A unified diff from `old_text` to `new_text`, or "" if they are equal."""


def apply_patch(files: dict[str, str], patch: str) -> dict[str, str]:
    """Applies a unified diff to `files` (file name to text) and returns the files afterwards,
    as a new dict; raises PatchError."""


def diffstat(patch: str, width: int) -> str:
    """A summary of the files `patch` changes, as described under "Patch statistics";
    raises PatchError."""
```

Include `Edit` and `PatchError` exactly as shown. Below, `Keep(x)`, `Delete(x)` and `Insert(x)` stand for `Edit("keep", x)`, `Edit("delete", x)` and `Edit("insert", x)`, and `BadHeader(line)`, `BadLine(line)`, `BadCount(hunk)`, `BadRange(hunk)` and `Mismatch(hunk, line)` stand for raising `PatchError("bad_header", line=...)`, `PatchError("bad_line", line=...)`, `PatchError("bad_count", hunk=...)`, `PatchError("bad_range", hunk=...)` and `PatchError("mismatch", hunk=..., line=...)`.

## Diffing lines

An edit script lists every line of `a` and every line of `b` once, in order: `Keep(x)` for a line in both, `Delete(x)` for a line only in `a`, `Insert(x)` for a line only in `b`. The `Keep` and `Delete` lines, in order, are `a`; the `Keep` and `Insert` lines are `b`. Lines are compared as exact strings: case, spaces and `\r` all count.

`diff_lines` chooses its script like this:

1. **Common prefix.** Let `p` be the largest number such that the first `p` lines of `a` and of `b` are equal. These `p` lines are `Keep`s at the start.
2. **Common suffix.** Of the lines left after the prefix, let `s` be the largest number such that the last `s` lines of `a` and of `b` are equal (`s` is at most `len(a) - p` and at most `len(b) - p`). These `s` lines are `Keep`s at the end.
3. **The middle.** What is left, `A` (`a` without its first `p` and last `s` lines) and `B` (the same for `b`), is turned into a script for `A` and `B` chosen by three rules, each one only choosing among the scripts the rules before it allow:
   1. **Most keeps.** The script keeps as many lines as possible: its number of `Keep`s is the length of a longest common subsequence of `A` and `B`.
   2. **Fewest changes.** Of those, it has the fewest *changes*, where a change is a maximal run of consecutive edits that aren't `Keep` (as under "Unified diffs"). For example, `[Delete("a"), Insert("b"), Keep("c"), Delete("d")]` has two changes.
   3. **Kind order.** Of those, it comes first in kind order: order the edit kinds `Keep` < `Delete` < `Insert`, and compare two scripts edit by edit from the start; at the first position where their kinds differ, the one with the smaller kind comes first.

The result is the prefix `Keep`s, then the middle script, then the suffix `Keep`s. For example:

- `["a", "b"]` to `["b", "a"]` gives `[Delete("a"), Keep("b"), Insert("a")]`;
- `["a", "b", "a"]` to `["a"]` gives `[Keep("a"), Delete("b"), Delete("a")]` (the prefix is taken before the suffix);
- `["x", "end"]` to `["end", "y", "end"]` gives `[Delete("x"), Insert("end"), Insert("y"), Keep("end")]` (the suffix `end` is kept first, so the middle is `["x"]` to `["end", "y"]`);
- `["a", "b", "a"]` to `["b", "c", "a", "b"]` gives `[Insert("b"), Insert("c"), Keep("a"), Keep("b"), Delete("a")]`: `[Delete("a"), Keep("b"), Insert("c"), Keep("a"), Insert("b")]` also keeps two lines and comes first in kind order, but it has three changes, not two.

## Unified diffs

**The lines of a text.** A text is split into lines at every `\n`, and each line keeps its `\n`. If the text doesn't end with `\n`, its last line has none; if it does, there is no empty line after the last `\n`. `""` has no lines. Only `\n` ends a line, and `\r` is an ordinary character (`str.splitlines()` also splits at `\r` and other characters, so it doesn't split this way). So `"a\nb"` has the lines `"a\n"` and `"b"`, and its last line differs from the last line of `"a\nb\n"`, which is `"b\n"`.

`unified` diffs the two texts' lines, `\n`s included, choosing the edit script as described under "Choosing the script" below. If the texts are equal, it returns `""`. Otherwise it returns:

- `--- ` and `old_name`, then `+++ ` and `new_name`, each on its own line: the names as given, nothing else;
- then the hunks, in order.

**Changes and hunks.** A *change* is a maximal run of consecutive edits that aren't `Keep`. Each change is shown with up to `context` `Keep` lines before it and up to `context` after it (fewer at the start or the end of the script). Two consecutive changes go into the same hunk when the number of `Keep` edits between them is at most `2 * context`, because their context lines would overlap or touch; otherwise they are in separate hunks. So a hunk runs from up to `context` `Keep`s before its first change to up to `context` `Keep`s after its last change, with every edit in between. `context` is never negative; with `context` 0, every change is a hunk of its own.

**Choosing the script.** `unified` doesn't simply use `diff_lines`: it follows the same steps, but in step 3 it applies one more rule, between "Most keeps" and "Fewest changes":

- **Fewest hunks.** Of the scripts that keep the most lines, it chooses one with the fewest hunks for this `context`. A script's number of hunks is 0 if it has no change, and otherwise 1 plus the number of pairs of consecutive changes with more than `2 * context` `Keep`s between them.

Then come "Fewest changes" and "Kind order", as for `diff_lines`. For example, `diff_lines` turns the lines `a`, `a`, `a` into `b`, `a`, `a`, `a`, `a`, `b` with `[Insert, Keep, Keep, Keep, Insert, Insert]` (two changes), and `unified` shows that script with `context` 0 or 3. With `context` 1, though, its two changes would be in separate hunks, so `unified` shows `[Insert, Keep, Keep, Insert, Keep, Insert]`: three changes, but only one hunk.

**Hunk header.** Each hunk starts with the line `@@ -OLD +NEW @@`, followed by a heading if there is one. `OLD` describes the hunk's old lines (its `Keep` and `Delete` edits) and `NEW` its new lines (its `Keep` and `Insert` edits). For each, let `count` be the number of such lines in the hunk and `before` the number of lines of that text that come before the hunk. The range is `S,count` with `S = before + 1`, except:

- when `count` is 1, the range is just `S` (as in `@@ -3 +3 @@`);
- when `count` is 0, the range is `before,0`: it names the line just before the hunk, or 0 at the start of the text. For example, `@@ -0,0 +1,2 @@` when the old text is empty, and `@@ -4,0 +5 @@` for a line inserted after line 4 with `context` 0.

**Heading.** The heading is the last line of the *old* text that comes before the hunk (one of its first `before` old lines, so never one of the hunk's own context lines) and starts with an ASCII letter (`A` to `Z`, `a` to `z`), `_` or `$`. If there is one, the header line is `@@ -OLD +NEW @@`, a space, and that line without its `\n`, cut to its first 40 characters if it is longer (nothing else is removed). Otherwise the header line ends with `@@`.

**Hunk body.** Then every edit of the hunk, in order, one per output line: a space for `Keep`, `-` for `Delete` or `+` for `Insert`, then the line without its `\n`, then `\n`. If the line has no `\n` (it is the last line of a text that doesn't end with a newline), it is followed by the line `\ No newline at end of file`. That happens whatever the edit is: `-`, `+` or a context line.

Every output line ends with `\n`. For example, `unified(old_name="a", new_name="b", old_text="x\nend", new_text="y\nend", context=3)` returns the text below, and with `old_text="int f()\n{\n  return 1;\n}\n"`, `new_text="int f()\n{\n  return 2;\n}\n"` and `context=1`, the hunk header is `@@ -2,3 +2,3 @@ int f()`.

```
--- a
+++ b
@@ -1,2 +1,2 @@
-x
+y
 end
\ No newline at end of file
```

## Applying a patch

`apply_patch` applies a patch in this format exactly: no fuzz, no searching for lines that moved. A patch may hold several *file sections*, one after another, as when the outputs of several `unified` calls are joined. If `patch` is `""`, it returns a copy of `files`, unchanged. Otherwise it reads the whole patch first, then applies its sections.

**Reading the patch.** The patch is split into lines the same way as a text (a last line without `\n` is fine), and the `\n`s are dropped. Lines are numbered from 1 and read from the top; the first problem found is raised.

1. **File header.** A file section starts with a line starting with `--- ` (three dashes and a space), otherwise `BadHeader(line)`, and the next line must start with `+++ `, otherwise `BadHeader(line)`. The section changes the file named by the rest of the `+++ ` line, exactly as written; the rest of the `--- ` line is ignored. The patch starts with a file section.
2. **Hunk header.** A file header is followed by one or more hunks, each a header line and a body. A hunk header is `@@ -R +R @@`, with single spaces and nothing before it, where each `R` is `start,count`, or `start` alone for a count of 1, and `start` and `count` are one or more ASCII digits (no sign or space). After the closing `@@` there is either nothing, or a space and any text (a heading, ignored). A line that should be a hunk header and isn't is `BadHeader(line)`.
3. **Hunk body.** The lines after a hunk header are its body. A body line starting with a space is a context line (in both texts), with `-` an old line, and with `+` a new line; its text is the rest of the line after that first character, plus a `\n`. A body line starting with `\` (whatever follows it) means that the body line just before it has no `\n`; it must come right after a context, `-` or `+` line of the same body, otherwise it is `BadLine(line)`. The body ends as soon as it has as many old lines (context and `-`) as the header's old count and as many new lines (context and `+`) as its new count; if the next line then starts with `\`, it belongs to the body too (and is `BadLine` if the body has no lines). While a body is not complete:
   - a line starting with a space, `-` or `+` that would make a count too large is `BadCount(hunk)`;
   - the end of the patch, or a line starting with `@@`, is `BadCount(hunk)`;
   - any other line (an empty line, or one starting with another character) is `BadLine(line)`.

   So a line starting with `--- ` or `+++ ` inside a body is an ordinary `-` or `+` line, and a body never ends early or late.
4. **After a body** comes another hunk header (a line starting with `@@`), the next file section (a line starting with `--- `), or the end of the patch. Any other line is `BadHeader(line)`. A missing line where a header is required (the end of the patch right after a `--- ` line or a `+++ ` line) is `BadHeader` with the number that line would have had.

Hunks are numbered from 1 across the whole patch, not per file. The whole patch is read before anything is applied, so a problem anywhere in the patch is reported even if an earlier hunk wouldn't apply.

**Applying the sections.** The sections are applied in order, each to the current text of its file: the text in `files`, or the result of an earlier section for the same file, or `""` if the file isn't in `files` yet (the result then adds it). Files the patch doesn't name are returned unchanged. The first error is raised.

For a section, the text is split into lines as under "Unified diffs", `\n`s included, and its hunks are applied in order. For a hunk with the ranges `-S,C +T,N`:

- Its position is `P = S` if `C > 0`, and `P = S + 1` if `C == 0` (the line it inserts before).
- It is `BadRange(hunk)` if any of these holds:
  - `P` is less than `E`, where `E` is 1 for the first hunk of the section and `P + C` of the previous hunk of the section for the others (hunks must be in order and may not overlap; a hunk with `C > 0` and `S == 0` is out of range too);
  - `P + C - 1` is more than the number of lines of the text (the hunk runs past the end);
  - `T` doesn't say where the hunk lands in the result: with `D` the sum of `N - C` over the earlier hunks of the section, `T` must be `P + D` if `N > 0`, and `P + D - 1` if `N == 0`.
- Otherwise its old lines (its context and `-` lines, each with its `\n` unless a `\` line follows it) must be exactly the text's lines `P` to `P + C - 1`, in order, including whether each has a `\n`. The first one that differs is `Mismatch(hunk, line)`, where `line` is its line number in the text the section is applied to.
- The hunk replaces those lines with its new lines (its context and `+` lines).

The section's result is the text's lines, with every hunk applied, joined. For any texts `a` and `b` and any `context`, `apply_patch({f: a}, unified(old_name=f, new_name=f, old_text=a, new_text=b, context=context))` returns `{f: b}`.

## Patch statistics

`diffstat` reads `patch` exactly as `apply_patch` does, with the same rules and the same errors, but applies nothing, so it never gives `BadRange` or `Mismatch`. If `patch` is `""`, it returns `""`. `width` is at least 1.

Each file the patch names (by its `+++` line, as under "Applying a patch") gets one line, in the order in which the files first appear in the patch; several sections for the same file give a single line. A file's *insertions* are its `+` body lines and its *deletions* its `-` body lines, over all its sections, and its *total* is their sum. Context lines and `\` lines don't count.

A file's line is:

- a space, then the file name, padded on the right with spaces to the length (in characters) of the longest name;
- ` | `, then the total, padded on the left with spaces to the number of digits of the largest total;
- then, if the file's bar isn't empty, a space and the bar. If the bar is empty, the line ends right after the total, with no space.

The bar is `+` repeated `p` times, then `-` repeated `q` times. Let `M` be the largest total of any file. If `M <= width`, `p` is the file's insertions and `q` its deletions. Otherwise both are scaled: a count `x` becomes 0 if it is 0, and otherwise `x * width / M` rounded to the nearest whole number, with halves rounded up, but at least 1. `p` and `q` are scaled separately, so a bar can be a little longer than `width`. (Python's `round()` rounds halves to the nearest even number, so `round(2.5)` is 2, not 3.)

After the file lines comes a summary line: ` N files changed`, then `, X insertions(+)`, then `, Y deletions(-)`, where `N` is the number of files, `X` the sum of their insertions and `Y` the sum of their deletions. Each of the words `file`, `insertion` and `deletion` loses its `s` when its number is 1 (`1 file changed`, `1 insertion(+)`, `1 deletion(-)`). The insertions part is left out when `X` is 0 and `Y` isn't, and the deletions part when `Y` is 0 and `X` isn't; when both are 0, both are shown.

Every line, the last one included, ends with `\n`. For example, for a patch that adds 10 lines to `src/main.gls` and removes 2, and removes 1 line from `README`, with `width` 10:

```
 src/main.gls | 12 ++++++++--
 README       |  1 -
 2 files changed, 10 insertions(+), 3 deletions(-)
```
