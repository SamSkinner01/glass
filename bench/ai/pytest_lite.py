#!/usr/bin/env python3
"""A tiny stand-in for pytest (Python stdlib only).

Usage: pytest_lite.py [--json] [--timeout SECONDS] test_file.py [...]

Runs every top-level `test_*` function (no fixtures) in definition order and
reports like pytest: asserts in the test file are rewritten, as pytest does,
so a failure shows the values on both sides of a comparison (and where two
sequences, mappings or strings first differ), followed by the traceback and
the failing frame's locals; then "N passed, M failed".
With --json it prints one object per test,
{"test": NAME, "outcome": "passed"|"failed", "message": TEXT}, and a final
{"summary": {"passed": N, "failed": M}}. Exits 0 only when every test passed.

The benchmark harness uses real pytest when it's installed and this runner
otherwise; the baseline test files work with both.
"""

import argparse
import ast
import importlib.util
import inspect
import json
import os
import signal
import sys
import traceback


class TestTimeout(Exception):
    pass


def _on_alarm(signum, frame):
    raise TestTimeout("test timed out")


def _short(value, limit=200):
    try:
        text = repr(value)
    except Exception as e:  # pragma: no cover - repr failures are rare
        text = f"<repr failed: {e}>"
    return text if len(text) <= limit else text[: limit - 3] + "..."


def describe_failure(exc):
    tb = exc.__traceback__
    while tb is not None and os.path.abspath(tb.tb_frame.f_code.co_filename) == os.path.abspath(__file__):
        tb = tb.tb_next  # hide this runner's own frames
    lines = traceback.format_exception(type(exc), exc, tb)
    text = "".join(lines)
    # Show the locals of the innermost frame that belongs to a test or solution file.
    frame = None
    while tb is not None:
        frame = tb.tb_frame
        tb = tb.tb_next
    if frame is not None and isinstance(exc, AssertionError):
        local_lines = [f"    {k} = {_short(v)}" for k, v in frame.f_locals.items()
                       if not k.startswith("__") and not k.startswith("_pl_")]
        if local_lines:
            text += "locals at the failing assert:\n" + "\n".join(local_lines[:30]) + "\n"
    return text


def _first_difference(left, right):
    if isinstance(left, str) and isinstance(right, str):
        for i, (a, b) in enumerate(zip(left, right)):
            if a != b:
                return f"strings differ at index {i}: {left[i:i + 30]!r} != {right[i:i + 30]!r}"
        if len(left) != len(right):
            return f"lengths differ: {len(left)} != {len(right)}"
    elif isinstance(left, (list, tuple)) and isinstance(right, (list, tuple)):
        for i, (a, b) in enumerate(zip(left, right)):
            if a != b:
                return f"at index {i}: {_short(a)} != {_short(b)}"
        if len(left) != len(right):
            extra = left[len(right):] if len(left) > len(right) else right[len(left):]
            side = "left" if len(left) > len(right) else "right"
            return f"lengths differ: {len(left)} != {len(right)}; {side} has extra items {_short(list(extra))}"
    elif isinstance(left, dict) and isinstance(right, dict):
        diffs = [f"{k!r}: {_short(left.get(k))} != {_short(right.get(k))}"
                 for k in list(left) + [k for k in right if k not in left] if left.get(k, object()) != right.get(k, object())]
        if diffs:
            return "differing keys: " + "; ".join(diffs[:5])
    return None


def _assert_compare_failed(source, left, op, right):
    lines = [f"assert {source}", f"  left:  {_short(left, 1000)}", f"  right: {_short(right, 1000)}"]
    if op == "==":
        diff = _first_difference(left, right)
        if diff:
            lines.append(f"  {diff}")
    return AssertionError("\n".join(lines))


def _assert_failed(source, value):
    return AssertionError(f"assert {source}\n  value: {_short(value, 1000)}")


_OPS = {ast.Eq: "==", ast.NotEq: "!=", ast.Lt: "<", ast.LtE: "<=", ast.Gt: ">", ast.GtE: ">=",
        ast.In: "in", ast.NotIn: "not in", ast.Is: "is", ast.IsNot: "is not"}


class _AssertRewriter(ast.NodeTransformer):
    """Rewrites `assert a OP b` so the failure message shows both values (like pytest)."""

    def visit_Assert(self, node):
        if node.msg is not None:
            return node
        test = node.test
        source = ast.unparse(test)
        name = lambda n, ctx=ast.Load: ast.Name(id=n, ctx=ctx())  # noqa: E731
        if isinstance(test, ast.Compare) and len(test.ops) == 1:
            stmts = [
                ast.Assign(targets=[name("_pl_left_", ast.Store)], value=test.left),
                ast.Assign(targets=[name("_pl_right_", ast.Store)], value=test.comparators[0]),
                ast.If(
                    test=ast.UnaryOp(op=ast.Not(), operand=ast.Compare(left=name("_pl_left_"), ops=test.ops,
                                                                       comparators=[name("_pl_right_")])),
                    body=[ast.Raise(exc=ast.Call(func=name("_pl_compare_failed_"), args=[
                        ast.Constant(source), name("_pl_left_"), ast.Constant(_OPS.get(type(test.ops[0]), "?")),
                        name("_pl_right_")], keywords=[]), cause=None)],
                    orelse=[]),
            ]
        else:
            stmts = [
                ast.Assign(targets=[name("_pl_value_", ast.Store)], value=test),
                ast.If(test=ast.UnaryOp(op=ast.Not(), operand=name("_pl_value_")),
                       body=[ast.Raise(exc=ast.Call(func=name("_pl_failed_"), args=[ast.Constant(source), name("_pl_value_")],
                                                    keywords=[]), cause=None)],
                       orelse=[]),
            ]
        for st in stmts:
            ast.copy_location(st, node)
            ast.fix_missing_locations(st)
        return stmts


def load_module(path):
    path = os.path.abspath(path)
    directory = os.path.dirname(path)
    if directory not in sys.path:
        sys.path.insert(0, directory)
    name = os.path.splitext(os.path.basename(path))[0]
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    with open(path, encoding="utf-8") as f:
        source = f.read()
    tree = ast.fix_missing_locations(_AssertRewriter().visit(ast.parse(source, path)))
    module.__dict__["_pl_compare_failed_"] = _assert_compare_failed
    module.__dict__["_pl_failed_"] = _assert_failed
    exec(compile(tree, path, "exec"), module.__dict__)
    return module


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--timeout", type=float, default=60.0, help="seconds per test")
    ap.add_argument("files", nargs="+")
    args = ap.parse_args(argv)

    passed = failed = 0
    has_alarm = hasattr(signal, "SIGALRM")
    if has_alarm:
        signal.signal(signal.SIGALRM, _on_alarm)

    for file in args.files:
        try:
            module = load_module(file)
        except BaseException as e:  # import errors are failures, like pytest's collection errors
            failed += 1
            msg = describe_failure(e)
            if args.json:
                print(json.dumps({"test": f"{file}::<collect>", "outcome": "failed", "message": msg}))
            else:
                print(f"ERROR collecting {file}\n{msg}")
            continue
        tests = [
            (name, fn)
            for name, fn in vars(module).items()
            if name.startswith("test_") and inspect.isfunction(fn) and fn.__module__ == module.__name__
        ]
        tests.sort(key=lambda t: t[1].__code__.co_firstlineno)
        for name, fn in tests:
            node = f"{os.path.basename(file)}::{name}"
            try:
                if has_alarm:
                    signal.setitimer(signal.ITIMER_REAL, args.timeout)
                try:
                    fn()
                finally:
                    if has_alarm:
                        signal.setitimer(signal.ITIMER_REAL, 0)
            except BaseException as e:
                if isinstance(e, KeyboardInterrupt):
                    raise
                failed += 1
                msg = describe_failure(e)
                if args.json:
                    print(json.dumps({"test": node, "outcome": "failed", "message": msg}))
                else:
                    print(f"FAILED {node}\n{msg}")
                continue
            passed += 1
            if args.json:
                print(json.dumps({"test": node, "outcome": "passed", "message": ""}))
            else:
                print(f"PASSED {node}")

    if args.json:
        print(json.dumps({"summary": {"passed": passed, "failed": failed}}))
    else:
        print(f"{passed} passed, {failed} failed")
    return 0 if failed == 0 and passed > 0 else 1


if __name__ == "__main__":
    sys.exit(main())
