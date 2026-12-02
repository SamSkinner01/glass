The hidden tests ran: 49 passed, 1 failed.

```
FAILED test_solution.py::test_a_body_longer_than_its_counts
Traceback (most recent call last):
  File "/tmp/glass-bench-fatttp8t/bench-alg_unified_diff-tlx3joeu/test_solution.py", line 455, in test_a_body_longer_than_its_counts
    assert error_of("a", "--- a\n+++ b\n@@ -1 +1 @@\n-a\n+b\n" + marker + marker) == ("bad_header", None, 7)
AssertionError: assert error_of('a', '--- a\n+++ b\n@@ -1 +1 @@\n-a\n+b\n' + marker + marker) == ('bad_header', None, 7)
  left:  ('bad_line', None, 7)
  right: ('bad_header', None, 7)
  at index 0: 'bad_line' != 'bad_header'
locals at the failing assert:
    two = '--- a\n+++ b\n@@ -1 +1 @@\n-a\n+A\n@@ -3,2 +3,2 @@\n c\n-d\n+D\n+E\n'
    marker = '\\ No newline at end of file\n'

49 passed, 1 failed
```

Fix the problems and reply with the complete contents of every file you change, in the same format as before.
