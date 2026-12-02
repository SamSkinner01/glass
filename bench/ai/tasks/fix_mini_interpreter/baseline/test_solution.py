import random

from errors import TallyError
from tally import format_source, run


def run_error(source):
    try:
        output = run(source)
    except TallyError as e:
        return str(e)
    raise AssertionError(f"run({source!r}) printed {output!r} instead of failing")


def format_error(source):
    try:
        output = format_source(source)
    except TallyError as e:
        return str(e)
    raise AssertionError(f"format_source({source!r}) returned {output!r} instead of failing")


def test_printing_values():
    assert run("print(42, -7, true, false, nil);") == "42 -7 true false nil\n"
    assert run('print("text", [1, "two", [true, nil]], []);') == 'text [1, "two", [true, nil]] []\n'
    assert run("print();") == "\n"
    assert run("fn named() {\n}\nprint(len, fn(x) { return x; }, named);\n") == "<builtin len> <fn> <fn named>\n"
    assert run('print(["a\\"b\\\\c\\nd\\te"], "a\\"b");') == '["a\\"b\\\\c\\nd\\te"] a"b\n'
    assert run('print(str([1, "x"]) + "!", str("plain"));') == '[1, "x"]! plain\n'


def test_strings_comments_and_layout():
    assert run('print("tab:\\tnew:\\nquote:\\" backslash:\\\\");') == 'tab:\tnew:\nquote:" backslash:\\\n'
    assert run('print(len("a\\nb"), len("héllo"), "héllo"[1]);') == "3 5 é\n"
    assert run('let s = "two\nlines";\nprint(s == "two\\nlines", len(s));') == "true 9\n"
    assert run('print("a\tb" == "a\\tb", "# not a comment");') == "true # not a comment\n"
    assert run("# a comment\nprint(1); # trailing\n\n\t print(2);#\n#") == "1\n2\n"
    assert run("print(1)\n;print(2)\n\n;") == "1\n2\n"


def test_lexical_errors():
    assert run_error("print(1 @ 2);") == "1:9: unexpected character `@`"
    assert run_error("print(1 ! 2);") == "1:9: unexpected character `!`"
    assert run_error("print(é);") == "1:7: unexpected character `é`"
    assert run_error('let s = "abc;\nprint(s);') == "1:9: unterminated string"
    assert run_error('print("abc\\') == "1:7: unterminated string"
    assert run_error('print("a\\qb");') == "1:9: invalid escape `\\q`"
    assert run("print(9223372036854775807);") == "9223372036854775807\n"
    assert run_error("print(9223372036854775808);") == "1:7: integer literal too large"
    assert run_error("print(;\n  @") == "2:3: unexpected character `@`"


def test_tab_stops():
    assert run_error("\tprint(x);") == "1:11: undefined variable `x`"
    assert run_error("{}\tprint(x);") == "1:11: undefined variable `x`"
    assert run_error("print(1,\tx);") == "1:13: undefined variable `x`"
    assert run_error("print(1,    \tx);") == "1:17: undefined variable `x`"
    assert run_error("# a\tb\n\tlet y = z;") == "2:13: undefined variable `z`"
    assert run_error("print(1,\t\t\tx);") == "1:21: undefined variable `x`"


def test_positions_after_a_multi_line_string():
    assert run_error('let greeting = "Hello,\nworld";\nprint(greting);') == "3:7: undefined variable `greting`"
    assert run_error('print("a\nbc", x);') == "2:6: undefined variable `x`"
    assert run_error('print("x\n\n", 1 / 0);') == "3:6: division by zero"
    assert run_error('let s = "\\n\\n";\nlet t = u;') == "2:9: undefined variable `u`"


def test_positions_after_a_tab_inside_a_string():
    assert run_error('print("a\tb", x);') == "1:17: undefined variable `x`"
    assert run_error('let s = "x\n\ty";  let t = q;') == "2:18: undefined variable `q`"
    assert run_error('print("\t", "\t\t", 1 + nil);') == "1:26: cannot apply `+` to int and nil"


def test_end_of_input():
    assert run_error("print(1") == "1:8: expected `)`, found end of input"
    assert run_error("if true {\n    print(1);\n") == "3:1: expected `}`, found end of input"
    assert run_error('print("a\nb"') == "2:3: expected `)`, found end of input"
    assert run_error("let x = ") == "1:9: expected an expression, found end of input"
    assert run_error("fn f() {\t") == "1:13: expected `}`, found end of input"
    assert run("") == ""


def test_arithmetic_precedence():
    assert run("print(1 + 2 * 3, (1 + 2) * 3, 10 - 4 - 3, 100 / 10 / 5, 2 * 3 % 4);") == "7 9 3 2 2\n"
    assert run("print(2 ** 3 ** 2, (2 ** 3) ** 2, -2 ** 2, (-2) ** 2, 2 * 3 ** 2);") == "512 64 -4 4 18\n"
    assert run("print(-3 * -2, 1 - -1, --5, 2 ** --2);") == "6 2 5 4\n"
    assert run("print(2 ** 0, 0 ** 0, 3 ** 1, 2 ** 10);") == "1 1 3 1024\n"
    assert run_error("print(2 ** -1);") == "1:9: negative exponent"


def test_not_binds_more_loosely_than_comparisons():
    assert run("print(not 1 == 2);") == "true\n"
    assert run('print(not 3 < 2, not "a" == "a");') == "true false\n"
    assert run("let xs = [];\nprint(not len(xs) > 0);") == "true\n"
    assert run("print(not 1 + 1 == 2 or false);") == "false\n"
    assert format_source("print(not x == 1 and y);") == "print(not x == 1 and y);\n"
    assert format_source("print(not a == b, not (a < b), (not a) < b);") == "print(not a == b, not a < b, (not a) < b);\n"


def test_not_with_comparisons_in_programs():
    assert run('fn is_empty(xs) {\n    return not len(xs) > 0;\n}\nlet n = 3;\nwhile not n == 0 {\n    print(n, is_empty(range(0, n)));\n    n = n - 1;\n}\nif not "a" < "b" {\n    print("no");\n} else {\n    print("yes");\n}\n') == "3 false\n2 false\n1 false\nyes\n"
    assert format_source("while not done(x) == true { }") == "while not done(x) == true {\n}\n"


def test_logical_precedence():
    assert run("print(true or false and false, (true or false) and false);") == "true false\n"
    assert run("print(not true or true, not false and false, not not true);") == "true false true\n"
    assert run("print(1 < 2 and 2 < 3, 1 == 1 or 1 / 0 == 0);") == "true true\n"


def test_and_and_or_short_circuit():
    assert run('fn loud(x) {\n    print("ran");\n    return x;\n}\nprint(false and loud(true));\nprint(true or loud(false));\nprint(true and loud(false));\nprint(false or loud(true));\n') == "false\ntrue\nran\nfalse\nran\ntrue\n"
    assert run("print(false and 1 / 0 == 0, true or [][0]);") == "false true\n"
    assert run("print(false and 7, true or nil);") == "false true\n"
    assert run_error("print(1 and true);") == "1:9: cannot apply `and` to int"
    assert run_error('print(false or "x");') == "1:13: cannot apply `or` to string"
    assert run_error("print(true and 7);") == "1:12: cannot apply `and` to int"


def test_chained_comparisons_are_errors():
    assert run_error("print(1 < 2 < 3);") == "1:13: comparison operators cannot be chained"
    assert run_error("print(1 == 1 != false);") == "1:14: comparison operators cannot be chained"
    assert run_error("print(1 + 2 < 3 + 4 == true);") == "1:21: comparison operators cannot be chained"
    assert run("print((1 < 2) == true, true == (1 < 2), 1 < 2 and 2 < 3);") == "true true true\n"


def test_syntax_errors():
    assert run_error("print(1)\nprint(2);") == "2:1: expected `;`, found `print`"
    assert run_error("let = 5;") == "1:5: expected a name, found `=`"
    assert run_error("let let = 1;") == "1:5: expected a name, found `let`"
    assert run_error("let x 5;") == "1:7: expected `=`, found `5`"
    assert run_error("xs[0] = 1;") == "1:7: expected `;`, found `=`"
    assert run_error("print(1, );") == "1:10: expected an expression, found `)`"
    assert run_error("print([1, 2);") == "1:12: expected `]`, found `)`"
    assert run_error("if true print(1);") == "1:9: expected `{`, found `print`"
    assert run_error("for x [1] {}") == "1:7: expected `in`, found `[`"
    assert run_error("else { }") == "1:1: expected an expression, found `else`"
    assert run_error("fn f(a, 1) {}") == "1:9: expected a name, found `1`"
    assert run_error('print("a" "b");') == "1:11: expected `)`, found a string"
    assert run_error("}") == "1:1: expected an expression, found `}`"


def test_calls_indexing_and_function_literals():
    assert run("fn adder(n) { return fn(x) { return x + n; }; }\nprint(adder(2)(3));") == "5\n"
    assert run('print([[1, 2], [3]][0][1], "abc"[2], [10, 20][1 + 0]);') == "2 c 20\n"
    assert run("print(fn(a, b) { return a * b; }(6, 7));") == "42\n"
    assert run("let f = fn() { };\nfn g() { return; }\nprint(f(), g());") == "nil nil\n"


def test_undefined_variables():
    assert run_error("print(x);\nlet x = 1;") == "1:7: undefined variable `x`"
    assert run_error("let x = x;") == "1:9: undefined variable `x`"
    assert run_error("fn f() { return later; }\nlet later = 1;") == "1:17: undefined variable `later`"
    assert run_error("y = 2;") == "1:1: undefined variable `y`"
    assert run_error("let f = fn() { return f; };") == "1:23: undefined variable `f`"
    assert run_error("fn is_even(n) { if n == 0 { return true; } return is_odd(n - 1); }\nfn is_odd(n) { return true; }") == "1:51: undefined variable `is_odd`"


def test_declarations_in_one_scope():
    assert run_error("let a = 1;\nlet a = 2;") == "2:5: `a` is already declared in this scope"
    assert run_error("fn f() {}\nlet f = 1;") == "2:5: `f` is already declared in this scope"
    assert run_error("let g = 1;\nfn g() {}") == "2:4: `g` is already declared in this scope"
    assert run_error("fn f(a, b, a) {}") == "1:12: `a` is already declared in this scope"
    assert run_error("fn f(x) { let x = 1; }") == "1:15: `x` is already declared in this scope"
    assert run_error("let a = b;\nlet a = 1;") == "1:9: undefined variable `b`"
    assert run("let a = 1;\n{\n    let a = 2;\n    print(a);\n}\nprint(a);") == "2\n1\n"
    assert run("fn f(x) {\n    {\n        let x = x * 2;\n        print(x);\n    }\n    print(x);\n}\nf(5);") == "10\n5\n"


def test_a_let_initializer_sees_the_outer_variable():
    assert run("let x = 1;\n{\n    let x = x + 1;\n    print(x);\n}\nprint(x);") == "2\n1\n"
    assert run("let n = 10;\nfn f() {\n    let n = n * 2;\n    return n;\n}\nprint(f(), n);") == "20 10\n"


def test_return_outside_a_function():
    assert run_error("return 1;") == "1:1: `return` outside a function"
    assert run_error("if true {\n    return;\n}") == "2:5: `return` outside a function"
    assert run_error("fn f() { return 1; }\nprint(f());\nreturn;") == "3:1: `return` outside a function"


def test_static_errors_stop_the_program_before_it_prints():
    assert run_error("print(1);\nprint(y);") == "2:7: undefined variable `y`"
    assert run_error("print(1);\nprint(1 +);") == "2:10: expected an expression, found `)`"
    assert run_error("print(1);\nprint(@);") == "2:7: unexpected character `@`"


def test_blocks_keep_their_declarations():
    assert run_error("if true {\n    let y = 1;\n}\nprint(y);") == "4:7: undefined variable `y`"
    assert run_error("while false {\n    let z = 1;\n}\nprint(z);") == "4:7: undefined variable `z`"
    assert run_error("{\n    let w = 1;\n}\nprint(w);") == "4:7: undefined variable `w`"
    assert run_error("for i in [1] {\n}\nprint(i);") == "3:7: undefined variable `i`"
    assert run_error("fn f(p) {\n}\nprint(p);") == "3:7: undefined variable `p`"
    assert run_error("if false {\n} else {\n    let e = 1;\n}\nprint(e);") == "5:7: undefined variable `e`"


def test_names_refer_to_the_declaration_before_them():
    assert run('let a = "global";\n{\n    fn show() {\n        print(a);\n    }\n    show();\n    let a = "block";\n    show();\n    print(a);\n}\n') == "global\nglobal\nblock\n"
    assert run('let x = "outer";\nfn f() {\n    let r = x;\n    let x = "inner";\n    return r + " " + x;\n}\nprint(f());\n') == "outer inner\n"


def test_builtins_can_be_shadowed():
    assert run("let len = 3;\nprint(len);") == "3\n"
    assert run('fn str(x) { return "custom"; }\nprint(str(1));') == "custom\n"
    assert run("{\n    let print = 1;\n}\nprint(2);") == "2\n"
    assert run("fn f(print) { return print; }\nprint(f(9));") == "9\n"
    assert run_error("let print = 1;\nprint(2);") == "2:6: cannot call int"


def test_integer_division_rounds_down():
    assert run("print(7 / 2, -7 / 2, 7 / -2, -7 / -2);") == "3 -4 -4 3\n"
    assert run("print(6 / 3, -6 / 3, 6 / -3, -6 / -3);") == "2 -2 -2 2\n"
    assert run("print(1 / -5, 0 / -5, -1 / 5, 13 / -4);") == "-1 0 -1 -4\n"


def test_remainder_has_the_sign_of_the_divisor():
    assert run("print(7 % 3, -7 % 3, 7 % -3, -7 % -3);") == "1 2 -2 -1\n"
    assert run("print(6 % -3, -6 % 3, 0 % -4, 13 % -4);") == "0 0 0 -3\n"
    assert run("let a = -17;\nlet b = 5;\nprint(a / b, a % b, a / b * b + a % b == a);") == "-4 3 true\n"


def test_division_by_zero():
    assert run_error("print(1 / 0);") == "1:9: division by zero"
    assert run_error("print(5 % (2 - 2));") == "1:9: division by zero"
    assert run_error('print("a" / 0);') == "1:11: cannot apply `/` to string and int"


def test_operator_type_errors():
    assert run_error('print(1 + "a");') == "1:9: cannot apply `+` to int and string"
    assert run_error("print([1] + 2);") == "1:11: cannot apply `+` to list and int"
    assert run_error('print("a" * 3);') == "1:11: cannot apply `*` to string and int"
    assert run_error("print(nil - 1);") == "1:11: cannot apply `-` to nil and int"
    assert run_error('print(-"a");') == "1:7: cannot apply `-` to string"
    assert run_error("print(not 0);") == "1:7: cannot apply `not` to int"
    assert run_error("print(true ** 2);") == "1:12: cannot apply `**` to bool and int"
    assert run('print("ab" + "cd", [1] + [2, 3], [] + []);') == "abcd [1, 2, 3] []\n"


def test_equality():
    assert run('print(1 == 1, 1 == true, nil == nil, nil == false, "1" == 1);') == "true false true false false\n"
    assert run('print([1, [2, "x"]] == [1, [2, "x"]], [1] == [1, 1], [] == [], [0] == [false]);') == "true false true false\n"
    assert run("let f = fn() { };\nlet g = f;\nprint(f == g, f == fn() { }, len == len, len == str);") == "true false true false\n"
    assert run("fn make() { return fn() { }; }\nprint(make() == make(), make == make);") == "false true\n"
    assert run("print(1 != 2, [1] != [1], nil != 0);") == "true false true\n"


def test_ordering():
    assert run("print(1 < 2, 2 <= 2, 3 > 4, 4 >= 5, -1 < 0);") == "true true false false true\n"
    assert run('print("B" < "a", "ab" < "b", "" < "a", "abc" <= "abc", "é" > "z");') == "true true true true true\n"
    assert run_error('print(1 < "2");') == "1:9: cannot apply `<` to int and string"
    assert run_error("print([1] < [2]);") == "1:11: cannot apply `<` to list and list"
    assert run_error("print(true >= false);") == "1:12: cannot apply `>=` to bool and bool"


def test_conditions_must_be_bools():
    assert run_error("if 1 { }") == "1:1: condition must be a bool, got int"
    assert run_error('print("before");\nwhile nil { }') == "before\n2:1: condition must be a bool, got nil"
    assert run_error('if false { } else if "yes" { }') == "1:19: condition must be a bool, got string"
    assert run("if 1 < 2 { print(1); } else { print(2); }\nif false { } else if true { print(3); }") == "1\n3\n"


def test_closures_capture_variables():
    assert run("fn make_counter() {\n    let n = 0;\n    return fn() {\n        n = n + 1;\n        return n;\n    };\n}\nlet a = make_counter();\nlet b = make_counter();\nprint(a(), a(), b(), a());\n") == "1 2 1 3\n"
    assert run("fn pair() {\n    let v = 0;\n    let get = fn() { return v; };\n    let set = fn(x) { v = x; };\n    return [get, set];\n}\nlet p = pair();\np[1](42);\nprint(p[0]());\n") == "42\n"
    assert run("let x = 1;\nlet f = fn() { return x; };\nx = 5;\nprint(f());") == "5\n"


def test_each_for_iteration_has_its_own_variable():
    assert run("let fs = [];\nfor i in [1, 2, 3] {\n    fs = push(fs, fn() { return i * 10; });\n}\nfor f in fs {\n    print(f());\n}\n") == "10\n20\n30\n"
    assert run("let fs = [];\nfor i in [1, 2] {\n    let f = fn() { return i; };\n    i = i * 100;\n    fs = push(fs, f);\n}\nprint(fs[0](), fs[1]());\n") == "100 200\n"


def test_functions_declared_in_a_for_body_keep_their_iteration():
    assert run('let fs = [];\nfor name in ["a", "b"] {\n    fn greet() {\n        return "hi " + name;\n    }\n    fs = push(fs, greet);\n}\nprint(fs[0](), fs[1]());\n') == "hi a hi b\n"
    assert run("let fs = [];\nfor i in [1, 2] {\n    for j in [10, 20] {\n        fs = push(fs, fn() { return i + j; });\n    }\n}\nfor f in fs {\n    print(f());\n}\n") == "11\n21\n12\n22\n"


def test_while_loops_run_their_block_afresh():
    assert run("let fs = [];\nlet i = 0;\nwhile i < 3 {\n    let j = i;\n    fs = push(fs, fn() { return j; });\n    i = i + 1;\n}\nprint(fs[0](), fs[1](), fs[2]());\n") == "0 1 2\n"
    assert run("let fs = [];\nlet i = 0;\nwhile i < 3 {\n    fs = push(fs, fn() { return i; });\n    i = i + 1;\n}\nprint(fs[0](), fs[1](), fs[2]());\n") == "3 3 3\n"


def test_for_loops():
    assert run("let total = 0;\nfor x in [1, 2, 3] {\n    total = total + x;\n}\nprint(total);") == "6\n"
    assert run("let xs = [1, 2];\nfor x in xs {\n    xs = push(xs, x * 10);\n}\nprint(xs);") == "[1, 2, 10, 20]\n"
    assert run_error('for c in "abc" { }') == "1:1: `for` needs a list, got string"
    assert run('for x in [] {\n    print(x);\n}\nprint("done");') == "done\n"
    assert run("for i in range(0, 3) {\n    print(i);\n}") == "0\n1\n2\n"


def test_recursion_and_early_returns():
    assert run("fn fact(n) {\n    if n <= 1 {\n        return 1;\n    }\n    return n * fact(n - 1);\n}\nprint(fact(10));") == "3628800\n"
    assert run("fn fib(n) {\n    if n < 2 {\n        return n;\n    }\n    return fib(n - 1) + fib(n - 2);\n}\nprint(fib(15));") == "610\n"
    assert run("fn find(xs, target) {\n    let i = 0;\n    while i < len(xs) {\n        if xs[i] == target {\n            return i;\n        }\n        i = i + 1;\n    }\n    return -1;\n}\nprint(find([4, 5, 6], 6), find([4, 5, 6], 7));\n") == "2 -1\n"
    assert run("fn first_even(xs) {\n    for x in xs {\n        if x % 2 == 0 {\n            return x;\n        }\n    }\n}\nprint(first_even([1, 3, 4, 6]), first_even([1]));\n") == "4 nil\n"


def test_calls_check_their_arguments():
    assert run_error("fn f(a, b) { return a; }\nprint(f(1));") == "2:8: expected 2 arguments, got 1"
    assert run_error("let g = fn(x) { return x; };\nprint(g(1, 2));") == "2:8: expected 1 argument, got 2"
    assert run_error("fn h() { }\nh(1);") == "2:2: expected 0 arguments, got 1"
    assert run_error("let n = 5;\nn(1);") == "2:2: cannot call int"
    assert run_error('print("x")(1);') == "x\n1:11: cannot call nil"
    assert run_error('let n = 5;\nn(print("arg"));') == "arg\n2:2: cannot call int"


def test_indexing_errors():
    assert run_error("print([1, 2, 3][3]);") == "1:16: index 3 is out of range for length 3"
    assert run_error('print("abc"[-1]);') == "1:12: index -1 is out of range for length 3"
    assert run_error('print([1]["0"]);') == "1:10: index must be an int, got string"
    assert run_error("print(5[0]);") == "1:8: cannot index int"
    assert run_error("print([][0]);") == "1:9: index 0 is out of range for length 0"


def test_builtins():
    assert run('print(len([1, 2, 3]), len(""), len("héllo"), len([[]]));') == "3 0 5 1\n"
    assert run("let xs = [1];\nlet ys = push(xs, 2);\nprint(xs, ys);") == "[1] [1, 2]\n"
    assert run('print(str(12) + str(true) + str(nil) + str("s") + str(["s"]));') == '12truenils["s"]\n'
    assert run("print(range(2, 5), range(3, 3), range(5, 2), range(-2, 0));") == "[2, 3, 4] [] [] [-2, -1]\n"
    assert run_error("print(len(5));") == "1:10: `len` needs a list or a string, got int"
    assert run_error('print(push("a", 1));') == "1:11: `push` needs a list, got string"
    assert run_error('print(range(1, "5"));') == "1:12: `range` needs ints, got string"
    assert run_error("print(range(true, 5));") == "1:12: `range` needs ints, got bool"
    assert run_error("print(len());") == "1:10: expected 1 argument, got 0"
    assert run_error("print(push([1]));") == "1:11: expected 2 arguments, got 1"
    assert run_error("print(str(1, 2));") == "1:10: expected 1 argument, got 2"


def test_runtime_errors_keep_the_output_before_them():
    assert run_error("print(1);\nprint(2);\nprint([1][5]);\nprint(3);") == "1\n2\n3:10: index 5 is out of range for length 1"
    assert run_error('fn f(x) {\n    print("in f");\n    return x / 0;\n}\nprint("start");\nf(1);') == "start\nin f\n3:14: division by zero"


def test_formatting_statements():
    assert format_source('# a comment\nlet   x=1;fn add( a,b ){return a+b;}\nif x>0{print( "pos" );}else if x<0 { print("neg"); } else {print("zero");}\nwhile false { }\nfor i in range(0,2) { x = x + i; }\n{ let y = [1,2 , 3]; print(y[0]); }\nfn nothing() { return; }\nprint(add(x, 2));\n') == 'let x = 1;\nfn add(a, b) {\n    return a + b;\n}\nif x > 0 {\n    print("pos");\n} else if x < 0 {\n    print("neg");\n} else {\n    print("zero");\n}\nwhile false {\n}\nfor i in range(0, 2) {\n    x = x + i;\n}\n{\n    let y = [1, 2, 3];\n    print(y[0]);\n}\nfn nothing() {\n    return;\n}\nprint(add(x, 2));\n'
    assert format_source("if a { } else { if b { } }") == "if a {\n} else if b {\n}\n"
    assert format_source("if a { } else { if b { } print(1); }") == "if a {\n} else {\n    if b {\n    }\n    print(1);\n}\n"
    assert format_source("if a { while b { if c { d = 1; } else { } } }") == "if a {\n    while b {\n        if c {\n            d = 1;\n        } else {\n        }\n    }\n}\n"
    assert format_source("") == ""
    assert format_source("# only a comment\n") == ""


def test_formatting_function_literals():
    assert format_source("let f = fn(a) { let g = fn() { return a; }; return g; };\nprint(apply(fn(x) { return x * 2; }, 3));") == "let f = fn(a) {\n    let g = fn() {\n        return a;\n    };\n    return g;\n};\nprint(apply(fn(x) {\n    return x * 2;\n}, 3));\n"
    assert format_source("if c { h(fn() { k(); }); }") == "if c {\n    h(fn() {\n        k();\n    });\n}\n"
    assert format_source("fn() {}(1);") == "fn() {\n}(1);\n"


def test_formatting_keeps_needed_parentheses():
    assert format_source("print(10 - (4 - 3));") == "print(10 - (4 - 3));\n"
    assert format_source("print(a - (b + c), a + (b - c), (a - b) + c, a / (b * c), a * (b / c), a % (b % c));") == "print(a - (b + c), a + (b - c), a - b + c, a / (b * c), a * (b / c), a % (b % c));\n"
    assert format_source("print(a - b - (c - d), (a / b) / c, a / (b / c), (a and b) and (c and d));") == "print(a - b - (c - d), a / b / c, a / (b / c), a and b and (c and d));\n"


def test_formatting_parenthesizes_and_comparisons_by_their_grouping():
    assert format_source("print((2 ** 3) ** 2, 2 ** (3 ** 2));") == "print((2 ** 3) ** 2, 2 ** 3 ** 2);\n"
    assert format_source("print((a < b) == c, a == (b < c), (a == b) != (c == d));") == "print((a < b) == c, a == (b < c), (a == b) != (c == d));\n"
    assert format_source("print(a and (b and c), (a or b) or c, (a or b) and c, a or (b and c));") == "print(a and (b and c), a or b or c, (a or b) and c, a or b and c);\n"
    assert format_source("print(2 ** (-1), (-2) ** 2, -(2 ** 2), 2 ** -x);") == "print(2 ** -1, (-2) ** 2, -2 ** 2, 2 ** -x);\n"


def test_formatting_drops_needless_parentheses():
    assert format_source("print(((1 + 2)) * 3, (a) + (b), f((x)), (f)(x), (xs)[0], -(x), not (x));") == "print((1 + 2) * 3, a + b, f(x), f(x), xs[0], -x, not x);\n"
    assert format_source("print((a * b) + c, a + (b * c), (-a) * b, -(a * b), (not a) and b, not (a and b));") == "print(a * b + c, a + b * c, -a * b, -(a * b), not a and b, not (a and b));\n"
    assert format_source("print(-(-x), not (not y), (a ** b)[0], (f(x))(y), a * (not b));") == "print(--x, not not y, (a ** b)[0], f(x)(y), a * (not b));\n"
    assert format_source("print([x, (y)], (fn() { })(), (-a)[0]);") == "print([x, y], fn() {\n}(), (-a)[0]);\n"


def test_formatting_literals():
    assert format_source('print("tab\\there", "a\\\\b", "q\\"q", "line\\nbreak", "");') == 'print("tab\\there", "a\\\\b", "q\\"q", "line\\nbreak", "");\n'
    assert format_source('print("a\tb", "c\nd");') == 'print("a\\tb", "c\\nd");\n'
    assert format_source("print(007, -0, true, false, nil, []);") == "print(7, -0, true, false, nil, []);\n"


def test_formatting_reports_syntax_errors_only():
    assert format_error("print(1 +);") == "1:10: expected an expression, found `)`"
    assert format_error('let s = "x\ny" @') == "2:4: unexpected character `@`"
    assert format_error("print(1 < 2 > 3);") == "1:13: comparison operators cannot be chained"
    assert format_source("print(undefined_thing);") == "print(undefined_thing);\n"
    assert format_source("return 5;") == "return 5;\n"



class Gen:
    """A generated expression: written with parentheses around every operation (full), written
    with only the parentheses the canonical layout keeps (minimal), the level of its outermost
    operation, and its value (an int or a bool)."""

    def __init__(self, full, minimal, level, value):
        self.full, self.minimal, self.level, self.value = full, minimal, level, value


def _wrap(g, min_level):
    return f"({g.minimal})" if g.level < min_level else g.minimal


def _literal(n):
    return Gen(str(n), str(n), 9, n)


def _flag(b):
    text = "true" if b else "false"
    return Gen(text, text, 9, b)


def _negate(g):
    return Gen(f"(-{g.full})", "-" + _wrap(g, 7), 7, -g.value)


def _invert(g):
    return Gen(f"(not {g.full})", "not " + _wrap(g, 3), 3, not g.value)


_VALUE = {
    "+": lambda a, b: a + b, "-": lambda a, b: a - b, "*": lambda a, b: a * b,
    "/": lambda a, b: a // b, "%": lambda a, b: a % b, "**": lambda a, b: a ** b,
    "<": lambda a, b: a < b, "<=": lambda a, b: a <= b, ">": lambda a, b: a > b,
    ">=": lambda a, b: a >= b, "==": lambda a, b: a == b, "!=": lambda a, b: a != b,
    "and": lambda a, b: a and b, "or": lambda a, b: a or b,
}


def _combine(op, level, left, right):
    """left op right, where op has the level `level`; `**` groups to the right, comparisons don't
    group, and every other operator groups to the left."""
    if op == "**":
        min_left, min_right = level + 1, 7
    elif level == 4:
        min_left, min_right = level + 1, level + 1
    else:
        min_left, min_right = level, level + 1
    return Gen(f"({left.full} {op} {right.full})",
               f"{_wrap(left, min_left)} {op} {_wrap(right, min_right)}",
               level, _VALUE[op](left.value, right.value))


def _power(rng):
    """A small power whose value is at most 81 in size."""
    k = rng.randrange(3)
    if k == 0:
        base = _literal(rng.randrange(4))
    elif k == 1:
        base = _negate(_literal(1 + rng.randrange(3)))
    else:
        base = _combine("**", 8, _literal(1 + rng.randrange(3)), _literal(rng.randrange(3)))
    k = rng.randrange(3)
    if k == 0:
        exponent = _literal(rng.randrange(3))
    elif k == 1:
        exponent = _negate(_negate(_literal(rng.randrange(3))))
    else:
        exponent = _combine("**", 8, _literal(1), _literal(rng.randrange(3)))
    return _combine("**", 8, base, exponent)


def _int_expr(rng, depth):
    """An int expression that can't fail."""
    if depth == 0 or rng.randrange(4) == 0:
        return _literal(rng.randrange(10))
    k = rng.randrange(7)
    if k == 0:
        return _negate(_int_expr(rng, depth - 1))
    if k in (1, 2, 3):
        op, level = [("+", 5), ("-", 5), ("*", 6)][k - 1]
        return _combine(op, level, _int_expr(rng, depth - 1), _int_expr(rng, depth - 1))
    if k in (4, 5):
        op = rng.choice(["/", "%"])
        left = _int_expr(rng, depth - 1)
        d = _literal(1 + rng.randrange(9))
        return _combine(op, 6, left, d if rng.randrange(2) == 0 else _negate(d))
    return _power(rng)


def _bool_expr(rng, depth):
    """A bool expression that can't fail."""
    if depth == 0 or rng.randrange(4) == 0:
        return _flag(rng.randrange(2) == 0)
    k = rng.randrange(5)
    if k == 0:
        return _invert(_bool_expr(rng, depth - 1))
    if k == 1:
        return _combine("and", 2, _bool_expr(rng, depth - 1), _bool_expr(rng, depth - 1))
    if k == 2:
        return _combine("or", 1, _bool_expr(rng, depth - 1), _bool_expr(rng, depth - 1))
    if k == 3:
        op = rng.choice(["<", "<=", ">", ">=", "==", "!="])
        return _combine(op, 4, _int_expr(rng, depth - 1), _int_expr(rng, depth - 1))
    op = rng.choice(["==", "!="])
    return _combine(op, 4, _bool_expr(rng, depth - 1), _bool_expr(rng, depth - 1))


def test_formatting_keeps_the_meaning_of_expressions():
    rng = random.Random(11)
    for _ in range(300):
        number = _int_expr(rng, 3)
        truth = _bool_expr(rng, 3)
        full = f"print({number.full}, {truth.full});"
        minimal = f"print({number.minimal}, {truth.minimal});\n"
        output = f"{number.value} {'true' if truth.value else 'false'}\n"
        assert run(full) == output
        assert format_source(full) == minimal
        assert format_source(minimal) == minimal
        assert run(minimal) == output


def test_division_and_remainder_round_down():
    rng = random.Random(5)
    cases = [(a, b) for a in (-7, 7, 0, -1, 1, -60, 59) for b in (-12, -3, -2, -1, 1, 2, 3, 11)]
    cases += [(rng.randrange(-60, 60), rng.choice([b for b in range(-12, 12) if b != 0])) for _ in range(150)]
    for a, b in cases:
        assert run(f"print({a} / {b}, {a} % {b});") == f"{a // b} {a % b}\n"
