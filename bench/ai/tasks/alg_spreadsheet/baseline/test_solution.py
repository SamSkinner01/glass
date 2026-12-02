import random

from sheet import Binary, Call, Neg, Num, Percent, Range, Ref, Str, evaluate, format_number, parse_formula


def n(whole):
    """The literal for a whole number."""
    return Num(whole * 10000)


def results(base, formulas):
    """Evaluates `base` plus each formula in Y1, Y2, ...; returns the formulas' display texts."""
    cells = dict(base)
    for i, formula in enumerate(formulas):
        cells[f"Y{i + 1}"] = formula
    out = evaluate(cells)
    return [out[f"Y{i + 1}"] for i in range(len(formulas))]


def show(units):
    """Display text of a number, written independently of the solution."""
    sign = "-" if units < 0 else ""
    text = f"{abs(units) // 10000}.{abs(units) % 10000:04d}".rstrip("0").rstrip(".")
    return sign + text


def mul_units(a, b):
    p = a * b
    q, r = divmod(abs(p), 10000)
    if 2 * r >= 10000:
        q += 1
    return q if p >= 0 else -q


def apply(op, a, b):
    if op == "+":
        return a + b
    if op == "-":
        return a - b
    return mul_units(a, b)


def test_format_number():
    assert format_number(0) == "0"
    assert format_number(25000) == "2.5"
    assert format_number(-25000) == "-2.5"
    assert format_number(10000) == "1"
    assert format_number(-10000) == "-1"
    assert format_number(-1) == "-0.0001"
    assert format_number(1230000) == "123"
    assert format_number(1001) == "0.1001"
    assert format_number(10) == "0.001"
    assert format_number(-123456789) == "-12345.6789"
    assert format_number(1234567890000) == "123456789"


def test_parse_number_literals():
    assert parse_formula("2.5") == Num(25000)
    assert parse_formula("007") == Num(70000)
    assert parse_formula("12.3400") == Num(123400)
    assert parse_formula("1.23456") == Num(12346)
    assert parse_formula("0.00005") == Num(1)
    assert parse_formula("0.000049999") == Num(0)
    assert parse_formula("1.00005") == Num(10001)
    assert parse_formula("0.99995") == Num(10000)
    assert parse_formula("123456789") == Num(1234567890000)


def test_parse_strings_and_references():
    assert parse_formula('"say ""hi"""') == Str('say "hi"')
    assert parse_formula('""') == Str("")
    assert parse_formula('""""') == Str('"')
    assert parse_formula('"a, (b) & c"') == Str("a, (b) & c")
    assert parse_formula("a1") == Ref("A1")
    assert parse_formula("b07") == Ref("B7")
    assert parse_formula("z99") == Ref("Z99")
    assert parse_formula("aa1") == Ref("AA1")
    assert parse_formula("a000") == Ref("A0")
    assert parse_formula("A100") == Ref("A100")
    assert parse_formula("b3:A01") == Range("B3", "A1")
    assert parse_formula("A1 : b2") == Range("A1", "B2")


def test_parse_arithmetic_precedence():
    assert parse_formula("1+2*3") == Binary("+", n(1), Binary("*", n(2), n(3)))
    assert parse_formula("1-2-3") == Binary("-", Binary("-", n(1), n(2)), n(3))
    assert parse_formula("8/4/2") == Binary("/", Binary("/", n(8), n(4)), n(2))
    assert parse_formula("2^3^2") == Binary("^", Binary("^", n(2), n(3)), n(2))
    assert parse_formula("-2^2") == Binary("^", Neg(n(2)), n(2))
    assert parse_formula("2^-1") == Binary("^", n(2), Neg(n(1)))
    assert parse_formula("2*-3^2") == Binary("*", n(2), Binary("^", Neg(n(3)), n(2)))
    assert parse_formula("--1") == Neg(Neg(n(1)))
    assert parse_formula("1 - -1") == Binary("-", n(1), Neg(n(1)))
    assert parse_formula("(1+2)*3") == Binary("*", Binary("+", n(1), n(2)), n(3))
    assert parse_formula("-(2^2)") == Neg(Binary("^", n(2), n(2)))
    assert parse_formula("2^3*4") == Binary("*", Binary("^", n(2), n(3)), n(4))


def test_parse_concatenation_and_comparison_precedence():
    assert parse_formula("1+2&3") == Binary("&", Binary("+", n(1), n(2)), n(3))
    assert parse_formula('"a"&1+2') == Binary("&", Str("a"), Binary("+", n(1), n(2)))
    assert parse_formula("1<2<3") == Binary("<", Binary("<", n(1), n(2)), n(3))
    assert parse_formula('1=1&""') == Binary("=", n(1), Binary("&", n(1), Str("")))
    assert parse_formula("1+1=2") == Binary("=", Binary("+", n(1), n(1)), n(2))
    assert parse_formula("a1<>b1") == Binary("<>", Ref("A1"), Ref("B1"))
    assert parse_formula("1<=2>=3") == Binary(">=", Binary("<=", n(1), n(2)), n(3))
    assert parse_formula('"x"&"y"&"z"') == Binary("&", Binary("&", Str("x"), Str("y")), Str("z"))


def test_parse_function_calls():
    assert parse_formula("sum(A1:B2, 3)") == Call("SUM", [Range("A1", "B2"), n(3)])
    assert parse_formula("Foo()") == Call("FOO", [])
    assert parse_formula('if(a1>0, "pos", -a1)') == Call(
        "IF", [Binary(">", Ref("A1"), n(0)), Str("pos"), Neg(Ref("A1"))]
    )
    assert parse_formula("LOG10 (100)") == Call("LOG10", [n(100)])
    assert parse_formula("max(min(1, 2), (3))") == Call("MAX", [Call("MIN", [n(1), n(2)]), n(3)])
    assert parse_formula("SUM((A1:B2))") == Call("SUM", [Range("A1", "B2")])
    assert parse_formula(" ( 1 ) ") == n(1)
    assert parse_formula("\t1\t+\t2") == Binary("+", n(1), n(2))
    assert parse_formula("a1(2)") == Call("A1", [n(2)])


def test_parse_percent():
    assert parse_formula("50%") == Percent(n(50))
    assert parse_formula("-50%") == Percent(Neg(n(50)))
    assert parse_formula("-(50%)") == Neg(Percent(n(50)))
    assert parse_formula("--1%") == Percent(Neg(Neg(n(1))))
    assert parse_formula("5%%") == Percent(Percent(n(5)))
    assert parse_formula("2^50%") == Binary("^", n(2), Percent(n(50)))
    assert parse_formula("-2^2%") == Binary("^", Neg(n(2)), Percent(n(2)))
    assert parse_formula("2*3%") == Binary("*", n(2), Percent(n(3)))
    assert parse_formula("(1+2) %") == Percent(Binary("+", n(1), n(2)))
    assert parse_formula("a1%+1") == Binary("+", Percent(Ref("A1")), n(1))


def test_parse_malformed_formulas():
    malformed = [
        "", "  ", "1+", "(1", "1)", "+1", "1 2", "SUM", "SUM(1,)", "SUM(,1)", "SUM(1,,2)", "SUM(1",
        '"abc', '"a""', ".5", "5.", "1..2", "1.2.3", "A1:5", "(A1):B2", "A1:B2:C3", "A1:SUM(1)",
        "=1", "1==2", "1=<2", "1< =2", "1<>", "A1!", "TRUE", "A", "A1B2", "$A$1", "1;2", "'a'",
        "1 + 2)", "()", "-", "2^", "1,2", "%", "%1", "1+%", "(%)", "-%",
    ]
    for text in malformed:
        assert parse_formula(text) is None, text


def test_literal_cells():
    cells = {
        "A1": "007", "A2": "1.50", "A3": "-0", "A4": "-0.00001", "A5": "2.00005", "A6": "-0.99995",
        "A7": "-3.25", "A8": "0.000049",
        "B1": "abc", "B2": " 5", "B3": "5 ", "B4": "+5", "B5": ".5", "B6": "5.", "B7": "1e3",
        "B8": "1_000", "B9": "1,000", "B10": "nan", "B11": "inf", "B12": " =1+1", "B13": "--1",
        "B14": "-", "B15": "Infinity", "B16": " ", "B17": "50%",
    }
    expected = {
        "A1": "7", "A2": "1.5", "A3": "0", "A4": "0", "A5": "2.0001", "A6": "-1", "A7": "-3.25",
        "A8": "0",
    }
    expected.update({k: v for k, v in cells.items() if k.startswith("B")})
    assert evaluate(cells) == expected


def test_keys_are_upper_cased_and_empty_cells_left_out():
    assert evaluate({"a1": "1", "b2": "=a1+1", "c3": "", "d4": "=C3"}) == {"A1": "1", "B2": "2", "D4": "0"}
    assert evaluate({}) == {}
    assert evaluate({"A1": ""}) == {}


def test_fixed_point_arithmetic():
    formulas = [
        "=1/3*3", "=2/3*3", "=0.1+0.2", "=0.0003*0.5", "=-0.0003*0.5", "=1/32", "=-1/32", "=2/3",
        "=-2/3", "=10-0.0001", "=1.5*1.5", "=0.0001/3", "=123456.789*1000", "=100000*0.00005",
        "=7/-2", "=0.0001*0.5",
    ]
    assert results({}, formulas) == [
        "0.9999", "2.0001", "0.3", "0.0002", "-0.0002", "0.0313", "-0.0313", "0.6667",
        "-0.6667", "9.9999", "2.25", "0", "123456789", "10",
        "-3.5", "0.0001",
    ]


def test_unary_minus_binds_tighter_than_power():
    formulas = [
        "=-2^2", "=2^3^2", "=2*-3^2", "=-(2^2)", "=2^-1", "=1+2*3", "=(1+2)*3", "=10-4-3", "=64/4/2",
        "=-A1^2", "=0-2^2", "=--3", "=2^3*2", "=-2^3",
    ]
    assert results({"A1": "3"}, formulas) == [
        "4", "64", "18", "-4", "0.5", "7", "9", "3", "8",
        "9", "-4", "3", "16", "-8",
    ]


def test_powers_round_at_every_step():
    formulas = [
        "=0.5^6", "=0.5^5", "=0.5^-6", "=1.5^3", "=(-2)^3", "=2^0", "=0^0", "=2^-2", "=3^-1",
        "=0.5^-2", "=1.1^-1", "=10^-4", "=0.9^20", "=1.05^-3", '="2"^"3"',
    ]
    assert results({}, formulas) == [
        "0.0157", "0.0313", "63.6943", "3.375", "-8", "1", "1", "0.25", "0.3333",
        "4", "0.9091", "0.0001", "0.1217", "0.8639", "8",
    ]


def test_power_errors():
    formulas = ["=2^0.5", "=4^(1/2)", "=0^-1", '="a"^2', '=2^"a"', "=0.01^-3", "=(-8)^(1/3)", "=A1^-1"]
    assert results({}, formulas) == [
        "#VALUE!", "#VALUE!", "#DIV/0!", "#VALUE!", "#VALUE!", "#DIV/0!", "#VALUE!", "#DIV/0!",
    ]


def test_comparisons():
    formulas = [
        "=1<2", "=2<1", "=1=1", "=1<>1", "=2>=2", "=2<=1", '="a"="A"', '="apple"<"Banana"',
        '="_"<"a"', '="a"<"ab"', '="b"<"ab"', '=1<"a"', '="1"=1', '=""<0', '=99999<""', '="a">5',
        "=1<2<3", "=3>2>1", "=1+1=2", '=1=1&""', '="x"<>"X"', "=-1<-0.5", "=(1&2)=12", '="5"<>5',
    ]
    assert results({}, formulas) == [
        "1", "0", "1", "0", "1", "0", "1", "1",
        "1", "1", "0", "1", "0", "0", "1", "1",
        "1", "0", "1", "0", "0", "1", "0", "1",
    ]


def test_comparisons_with_empty_cells():
    base = {"B1": "=A1", "C1": '=A1&""'}
    formulas = [
        "=A1=0", '=A1=""', "=A1<1", '=A1<"a"', "=A1=A2", "=A1>-1", "=A1<-1", '=B1=""', "=B1=0",
        '=C1=""', "=C1=0", '=A1="0"',
    ]
    assert results(base, formulas) == ["1", "1", "1", "1", "1", "1", "0", "0", "1", "1", "0", "0"]
    out = evaluate(base)
    assert out == {"B1": "0", "C1": ""}


def test_concatenation():
    formulas = [
        '="a"&"b"', "=1&2", '=1/3&""', '=-0.5&"%"', "=1+2&3+4", "=(1+2&3+4)+1", '="say ""hi"""',
        '=A1&"x"', '=B1&"x"', '=2.50&""', '=""', "=1&1/0", '="a"&-"b"',
    ]
    assert results({"B1": "=A1"}, formulas) == [
        "ab", "12", "0.3333", "-0.5%", "37", "38", 'say "hi"',
        "x", "0x", "2.5", "", "#DIV/0!", "#VALUE!",
    ]


def test_arithmetic_converts_text_only_when_it_is_exactly_a_number():
    base = {"A1": " 5", "A2": "abc", "A3": "1e3", "A4": "5", "B1": '="5"', "B2": '="-0.50"', "B3": '=""'}
    formulas = [
        '="5"+1', "=A1+1", "=A2*1", '=-"a"', "=A3/1", "=-A2", "=B1+0", "=A4+1", "=B1", '=-"2"', "=B2*2",
        "=B3+1", '="+5"+0', '="007"+0', '="5."+0', '="1.00005"*1', "=(1&2)+1", '=(1&" ")+1',
        '="1e3"*1', '=" 5"*1', '="12.5"/"0"',
    ]
    assert results(base, formulas) == [
        "6", "#VALUE!", "#VALUE!", "#VALUE!", "#VALUE!", "#VALUE!", "5", "6", "5", "-2", "-1",
        "#VALUE!", "#VALUE!", "7", "#VALUE!", "1.0001", "13", "#VALUE!",
        "#VALUE!", "#VALUE!", "#DIV/0!",
    ]


def test_percent():
    formulas = [
        "=50%", "=-50%", "=5%%", "=2^200%", "=4^50%", "=0.005%", "=-0.005%", "=0.0049%", "=A1%",
        '="50"%', '="x"%', "=(1/0)%", "=A1:A2%", "=10%*3", "=1+50%", '=50%&""', "=-50%^2", "=150%%%",
    ]
    assert results({}, formulas) == [
        "0.5", "-0.5", "0.0005", "4", "#VALUE!", "0.0001", "-0.0001", "0", "0",
        "0.5", "#VALUE!", "#DIV/0!", "#VALUE!", "0.3", "1.5", "0.5", "0.25", "0.0002",
    ]


def test_empty_references_count_as_zero():
    formulas = ["=A1+1", "=A1", "=-A1", "=5/A1", "=A1*3", "=A1^0", "=Z99", "=A1-A2"]
    assert results({}, formulas) == ["1", "0", "0", "#DIV/0!", "0", "1", "0", "0"]


def test_references_ignore_case_and_leading_zeros():
    cells = {"a1": "2", "B2": "3", "c3": "=a01*b002+A1", "d4": "=SUM(a1:B02)", "e5": "=sum(B2:a01)"}
    assert evaluate(cells) == {"A1": "2", "B2": "3", "C3": "8", "D4": "5", "E5": "5"}


def test_references_outside_the_grid():
    formulas = [
        "=A100", "=AA1", "=A0", "=a000", "=SUM(A1:A100)", "=SUM(AA1:B2)", "=IF(1, 2, A100)",
        "=COUNT(A1, Z100)", "=COUNT(A1:A100)", "=A1:A2", "=-A1:A2", "=A100:A101", "=SUM(A100)",
        "=MAX(A1, B0)",
    ]
    assert results({"A1": "4", "A2": "x"}, formulas) == [
        "#REF!", "#REF!", "#REF!", "#REF!", "#REF!", "#REF!", "2",
        "1", "0", "#VALUE!", "#VALUE!", "#VALUE!", "#REF!",
        "#REF!",
    ]


def test_operators_see_errors_before_types():
    formulas = [
        '="a"+1/0', '=1/0+"a"', '=("a"+1)+1/0', "=1/0+A100", "=A100+1/0", "=-(1/0)", "=(1/0)&A100",
        "=A100<1/0", '="a"^(1/0)', "=2^0.5+1/0", '="a"*FOO()', "=(1/0)=(1/0)",
    ]
    assert results({}, formulas) == [
        "#DIV/0!", "#DIV/0!", "#VALUE!", "#DIV/0!", "#REF!", "#DIV/0!", "#DIV/0!",
        "#REF!", "#DIV/0!", "#VALUE!", "#NAME?", "#DIV/0!",
    ]


def test_unknown_functions_and_argument_counts():
    formulas = [
        "=FOO(1)", "=foo(1/0)", "=FOO()", "=SUM()", "=ROUND(1)", "=ROUND(1,2,3)", "=IF(1,2)",
        "=IF(1/0, 1)", "=AVERAGE()", "=sum(1, 2)", "=1+FOO(2)", "=A100+FOO(2)", "=COUNTIFS(A1, 1)",
        "=A1(2)",
    ]
    assert results({}, formulas) == [
        "#NAME?", "#NAME?", "#NAME?", "#VALUE!", "#VALUE!", "#VALUE!", "#VALUE!",
        "#VALUE!", "#VALUE!", "3", "#NAME?", "#REF!", "#NAME?",
        "#NAME?",
    ]


def test_sum_min_and_max():
    base = {"A1": "1.5", "A2": "x", "A4": "-2", "B1": "0.25", "B5": '="3"'}
    formulas = [
        "=SUM(A1:A4)", "=SUM(A1:A4, 10)", "=SUM(B1, A1)", "=MIN(A1:B4)", "=MAX(A1:B4)", "=MAX(-5, -3)",
        "=MIN(3, 5)", "=MIN(A2:A3)", "=MAX(A2:A3)", "=SUM(A2)", "=SUM(A2:A3)", '=SUM("a")',
        '=SUM("3")', "=SUM(A1, A3)", "=MAX(A3, -1)", "=MIN(A3+0, 1)", "=MAX(A2, -1)", "=SUM((A1:A4))",
        '=SUM(A2&"")', "=SUM(B5)", "=SUM(B1:B5)", "=SUM(B5+0)", "=COUNT(B5)", '=COUNT(B5&"")',
        '=MAX("-1", -5)', '=AVERAGE("1", "2")',
    ]
    assert results(base, formulas) == [
        "-0.5", "9.5", "1.75", "-2", "1.5", "-3",
        "3", "0", "0", "0", "0", "#VALUE!",
        "3", "1.5", "-1", "0", "-1", "-0.5",
        "#VALUE!", "0", "0.25", "3", "0", "1",
        "-1", "1.5",
    ]


def test_average_and_count():
    base = {"A1": "1", "A2": "2", "A3": "2", "A4": "x", "A6": "=1/0", "B1": "0"}
    formulas = [
        "=AVERAGE(A1:A3)", "=AVERAGE(A1:A5)", "=AVERAGE(A1, B1)", "=AVERAGE(A4:A5)",
        "=AVERAGE(-0.0001, -0.0002)", "=AVERAGE(0.0001, 0.0002)", "=COUNT(A1:A6)", "=COUNT(A1:B6)",
        '=COUNT(1, "a", 1/0, A5, A4)', "=COUNT(A5+0)", "=COUNT(A1:A100)", "=AVERAGE(A1:A6)",
        "=COUNT(A6)", '=COUNT("1")', "=AVERAGE(A5+0, 3)", '=COUNT("1x")',
    ]
    assert results(base, formulas) == [
        "1.6667", "1.6667", "0.5", "#DIV/0!",
        "-0.0002", "0.0002", "3", "4",
        "1", "1", "0", "#DIV/0!",
        "0", "1", "1.5", "0",
    ]


def test_the_first_error_in_an_aggregate_wins_row_by_row():
    base = {"A1": "1", "B1": "=1/0", "A2": '="x"+1', "B2": "2"}
    formulas = [
        "=SUM(A1:B2)", "=SUM(B2:A1)", "=SUM(A2:B2, B1)", "=MAX(A2, B1)", '=MIN("a", 1/0)',
        "=SUM(A100, 1/0)", "=AVERAGE(1/0, A100)", "=SUM(A1:A2)", "=COUNT(A1:B2)", "=MIN(A1:B2)",
        "=SUM(1, FOO(), 1/0)",
    ]
    assert results(base, formulas) == [
        "#DIV/0!", "#DIV/0!", "#VALUE!", "#VALUE!", "#VALUE!",
        "#REF!", "#DIV/0!", "#VALUE!", "2", "#DIV/0!",
        "#NAME?",
    ]


def test_ranges_in_any_corner_order():
    base = {"A1": "1", "B1": "2", "A2": "3", "B2": "4", "A3": "5", "B3": "6"}
    formulas = [
        "=SUM(A1:B3)", "=SUM(B3:A1)", "=SUM(A3:B1)", "=SUM(B1:A3)", "=SUM(A2:A2)", "=SUM(b1:b3)",
        "=SUM(A2:B2, A1)", "=COUNT(A1:B99)", "=MAX(C1:A3)", "=AVERAGE(A3:B3)",
    ]
    assert results(base, formulas) == ["21", "21", "21", "21", "3", "12", "8", "6", "6", "5.5"]


def test_round():
    formulas = [
        "=ROUND(2.5, 0)", "=ROUND(-2.5, 0)", "=ROUND(0.125, 2)", "=ROUND(-0.125, 2)",
        "=ROUND(1234.5678, -2)", "=ROUND(1250, -2)", "=ROUND(-1250, -2)", "=ROUND(-0.4, 0)",
        "=ROUND(2.567, 1.9)", "=ROUND(1234.5678, -0.5)", "=ROUND(1.23456, 10)", "=ROUND(1.2345, 4)",
        "=ROUND(1.2345, 3)", "=ROUND(5, -10)", "=ROUND(A1, 1)", "=ROUND(2.45, 1)", "=ROUND(0.5, 0)",
        "=ROUND(1.5, 0)", '=ROUND("2.5", "0")', "=ROUND(-1.5%, 2)",
    ]
    assert results({}, formulas) == [
        "3", "-3", "0.13", "-0.13",
        "1200", "1300", "-1300", "0",
        "2.6", "1235", "1.2346", "1.2345",
        "1.235", "0", "0", "2.5", "1",
        "2", "3", "-0.02",
    ]


def test_round_evaluates_its_arguments_in_order():
    formulas = ['=ROUND("a", 1/0)', '=ROUND(1/0, "a")', '=ROUND(1, "a")', "=ROUND(A1:A2, 0)",
                "=ROUND(2, A1:A2)", "=ROUND(FOO(), 1/0)"]
    assert results({}, formulas) == ["#VALUE!", "#DIV/0!", "#VALUE!", "#VALUE!", "#VALUE!", "#NAME?"]


def test_if_evaluates_only_the_chosen_branch():
    formulas = [
        "=IF(1, 2, 1/0)", "=IF(0, 1/0, 3)", '=IF(A1, "yes", "no")', '=IF(-0.0001, "yes", "no")',
        '=IF("a", 1, 2)', "=IF(B1, 1, 2)", "=IF(1/0, 1, 2)", "=IF(1, A1, 2)", '=IF(1, A1, 2)&"x"',
        '=IF(2>1, "a", 1/0)&"b"', '=IF(0, 1, "no")', "=IF(1, 1/0, 2)", "=IF(1, A1:A2, 0)",
        "=SUM(IF(1, A1, 5), 1)", "=COUNT(IF(1, A1, 5))", "=IF(0, FOO(), A100)", "=if(1, 2, 3)",
        '=IF("0", 1, 2)', '=IF(" 1", 1, 2)', '=IF("0.0001", 1, 2)',
    ]
    assert results({"B1": "x"}, formulas) == [
        "2", "3", "no", "yes",
        "#VALUE!", "#VALUE!", "#DIV/0!", "0", "x",
        "ab", "no", "#DIV/0!", "#VALUE!",
        "1", "1", "#REF!", "2",
        "2", "#VALUE!", "1",
    ]


COUNTIF_TABLE = {
    "A1": "3", "A2": '="3"', "A3": "apple", "A5": '=""',
    "A6": "=1/0", "A7": "Apple Pie", "A8": "10", "A9": "1*",
    "A10": "-1.5", "A11": "a?c", "A12": "abc", "A13": "~x",
    "A14": "=Z9",
}


def test_countif_criteria():
    formulas = [
        "=COUNTIF(A1:A14, 3)", '=COUNTIF(A1:A14, "3")', '=COUNTIF(A1:A14, "=3")', '=COUNTIF(A1:A14, "<>3")',
        '=COUNTIF(A1:A14, ">2")', '=COUNTIF(A1:A14, "<=0")', '=COUNTIF(A1:A14, "")', '=COUNTIF(A1:A14, "=")',
        '=COUNTIF(A1:A14, "<>")', "=COUNTIF(A1:A14, Z1)", '=COUNTIF(A1:A14, "apple")', '=COUNTIF(A1:A14, "APPLE*")',
        '=COUNTIF(A1:A14, "a?c")', '=COUNTIF(A1:A14, "a~?c")', '=COUNTIF(A1:A14, "*")', '=COUNTIF(A1:A14, "?*")',
        '=COUNTIF(A1:A14, "1*")', '=COUNTIF(A1:A14, "~x")', '=COUNTIF(A1:A14, "~~x")', '=COUNTIF(A1:A14, ">b")',
        '=COUNTIF(A1:A14, ">=A")', '=COUNTIF(A1:A14, "<a")', "=COUNTIF(A1:A14, 1/0)", '=COUNTIF(A1:A14, "= 3")',
        '=COUNTIF(A1:A14, ">1e3")', '=COUNTIF(A1:A14, "<>apple*")', "=COUNTIF(A1:A14, 0)", '=COUNTIF(A1:A14, "-1.50")',
        '=COUNTIF(A1:A14, ">")', '=COUNTIF(A1:A14, "<=")', "=COUNTIF(A1:A14, A2)", '=COUNTIF(A1:A14, "*c")',
        '=COUNTIF(A1:A14, "<>*")', "=COUNTIF(A1:A14, -0)", '=COUNTIF(A14:A1, "*")', "=COUNTIF(A1, 3)",
        '=countif(a1:a14, "ABC")', "=COUNTIF((A1:A14), 3)", "=COUNTIF(A1:A14, 3)+0.5",
    ]
    assert results(COUNTIF_TABLE, formulas) == [
        "2", "2", "2", "12", "2", "2", "2", "2",
        "12", "2", "1", "2", "2", "1", "8", "7",
        "1", "1", "1", "1", "5", "3", "#DIV/0!", "0",
        "6", "12", "1", "1", "7", "1", "2", "2",
        "6", "1", "8", "1", "1", "2", "2.5",
    ]


def test_countif_checks_its_arguments():
    formulas = [
        "=COUNTIF(5, 1)", "=COUNTIF(A1:A100, 1/0)", "=COUNTIF(A1:A14)", "=COUNTIF(A1:A14, A1:A2)",
        "=COUNTIF(A1:A14+1, 1)", "=COUNTIF(A1:A14, 1, 1)", "=COUNTIF(A1:A14, FOO())", "=COUNTIF(A0, 1)",
    ]
    assert results(COUNTIF_TABLE, formulas) == [
        "#VALUE!", "#REF!", "#VALUE!", "#VALUE!", "#VALUE!", "#VALUE!", "#NAME?", "#REF!",
    ]


SUMIF_TABLE = {
    "A1": "x", "B1": "10", "A2": "y", "B2": "20",
    "A3": "X", "B3": '="5"', "A4": "z", "B4": "=1/0",
    "A5": "x", "B5": "2.5", "B6": "7", "C1": "=1/0",
    "C2": "=FOO()", "C3": "1", "C4": "2", "C5": "3",
    "D1": "1", "D2": "-2", "D3": "x", "D5": "=1/0",
    "D6": "4", "E1": "100", "E2": "1000",
}


def test_sumif():
    formulas = [
        '=SUMIF(A1:A6, "x", B1:B6)', '=SUMIF(A1:A6, "x", B1)', '=SUMIF(A1:A6, "x", B1:C99)',
        '=SUMIF(A1:A6, "<>x", B1:B6)', '=SUMIF(A1:A6, "y", B1:B6)', '=SUMIF(A1:A6, "", B1:B6)',
        '=SUMIF(A1:A6, "q", B1:B6)', '=SUMIF(D1:D6, ">0")', '=SUMIF(D1:D6, "<>0")',
        '=SUMIF(D1:D4, "<>0")', '=SUMIF(A1:A6, "x", C1:C2)', '=SUMIF(A2:A6, "x", C1)',
        '=SUMIF(A5:A6, "x", C3)', '=SUMIF(A1:B2, ">5", D1)', '=SUMIF(A1:A6, "x", B98)',
        "=SUMIF(A1:A6, 1/0, B98)", "=SUMIF(A1:A6, 1/0, B1)", '=SUMIF(A1:A6, "x", 5)',
        '=SUMIF(A1:A6, "x", B1:B100)', "=SUMIF(A1:A6)", '=SUMIF(A1:A6, "x", B1:B6, 1)',
        "=SUMIF(B1:B6, 7)", '=SUMIF(B1:B6, "5")', '=SUMIF(B1:B6, ">=10")',
        '=SUMIF(A1:A6, "[xy]", B1:B6)', '=SUMIF(A1:A2, "*", C5:B1)', '=SUMIF(A1:A6, "x", Z95)',
        '=SUMIF(A1:A3, "?", Z1)', '=SUMIF(A1:B3, "?", Z1)', "=SUMIF(5, 1/0, B98)",
    ]
    assert results(SUMIF_TABLE, formulas) == [
        "12.5", "12.5", "12.5", "#DIV/0!", "20", "7",
        "0", "5", "#DIV/0!", "-1", "#DIV/0!", "#NAME?",
        "1", "1100", "#REF!", "#REF!", "#DIV/0!", "#VALUE!",
        "#REF!", "#VALUE!", "#VALUE!", "7", "0", "30",
        "0", "30", "#REF!", "0", "#REF!", "#VALUE!",
    ]


def test_sumif_refers_to_its_whole_sum_area():
    cells = {
        "G1": "1", "G2": "0", "G3": "1", "H1": "5",
        "H2": "=SUMIF(G1:G3, 1, H1)", "H3": "6", "I1": "=SUMIF(G1:G3, 1, I2)", "I2": "3",
        "I3": "=I1+1", "I4": "4", "J1": "=SUMIF(G1:G3, 1, J98)", "J99": "=J1",
        "K1": "=SUMIF(G1:G3, 1, K2, 5)", "K3": "=K1", "L1": "=SUMIF(5, 1, L2)", "L3": "=L1",
        "M1": "=SUMIF(G1:G3, 1)", "M2": "=sumif(G1:G2, 1, m3)", "M4": "=M2", "N1": "=COUNTIF(G1:G3, 1)+SUMIF(G1:G3, 1, O1)",
        "O1": "2", "O3": "8",
    }
    assert evaluate(cells) == {
        "G1": "1", "G2": "0", "G3": "1", "H1": "5",
        "H2": "#CYCLE!", "H3": "6", "I1": "#CYCLE!", "I2": "3",
        "I3": "#CYCLE!", "I4": "4", "J1": "#CYCLE!", "J99": "#CYCLE!",
        "K1": "#VALUE!", "K3": "#VALUE!", "L1": "#VALUE!", "L3": "#VALUE!",
        "M1": "2", "M2": "#CYCLE!", "M4": "#CYCLE!", "N1": "12",
        "O1": "2", "O3": "8",
    }


def test_formula_values_seen_by_other_cells():
    cells = {
        "B1": "=A1", "C1": '=B1&"x"', "D1": '="5"', "D2": "=D1+1", "E1": "=1<2", "E2": "=E1+1",
        "F1": '=""', "F2": "=COUNT(F1)", "F3": "=COUNT(B1)", "F4": "=COUNT(A1)", "F5": '=F1=""',
        "F6": "=F1=0",
    }
    assert evaluate(cells) == {
        "B1": "0", "C1": "0x", "D1": "5", "D2": "6", "E1": "1", "E2": "2",
        "F1": "", "F2": "0", "F3": "1", "F4": "0", "F5": "1",
        "F6": "0",
    }


def test_a_cycle_and_the_cells_that_depend_on_it():
    cells = {
        "A1": "=B1+1", "B1": "=A1", "C1": "=A1+1", "D1": "=COUNT(A1:B1)", "E1": "=IF(1, 5, A1)",
        "F1": "=IF(0, 5, A1)", "G1": "=SUM(A1, 1/0)", "H1": "=SUM(1/0, A1)", "I1": '=A1&"x"',
        "J1": "=1/0+A1", "K1": "=C1*2", "L1": "=COUNT(C1, D1, E1)", "M1": '=COUNTIF(A1:B1, "<>1")',
        "N1": "=SUMIF(E1:F1, 5)",
    }
    assert evaluate(cells) == {
        "A1": "#CYCLE!", "B1": "#CYCLE!", "C1": "#CYCLE!", "D1": "0", "E1": "5",
        "F1": "#CYCLE!", "G1": "#CYCLE!", "H1": "#DIV/0!", "I1": "#CYCLE!",
        "J1": "#DIV/0!", "K1": "#CYCLE!", "L1": "2", "M1": "2",
        "N1": "5",
    }


def test_self_references_count_even_when_not_followed():
    cells = {
        "A1": "=A1+1", "A2": "=IF(1, 5, A2)", "A3": "=SUM(A1:A5)", "A4": "=FOO(A4)", "A5": "=COUNT(A5)",
        "A6": "=A6:A7", "B1": "=SUM(B1:B100)", "B2": "=IF(0, B2, 1)", "B3": "=COUNT(A1:A2)",
        "B4": "=B5+", "B5": "=B4", "B6": "=IF(1, 2, B100)", "B7": "=b07",
        "C3": '=COUNTIF(C2:D3, "k")', "C2": "k", "D2": "v", "C4": '=COUNTIF(C2:D2, "k")',
    }
    assert evaluate(cells) == {
        "A1": "#CYCLE!", "A2": "#CYCLE!", "A3": "#CYCLE!", "A4": "#CYCLE!", "A5": "#CYCLE!",
        "A6": "#CYCLE!", "B1": "#REF!", "B2": "#CYCLE!", "B3": "0",
        "B4": "#PARSE!", "B5": "#PARSE!", "B6": "2", "B7": "#CYCLE!",
        "C3": "#CYCLE!", "C2": "k", "D2": "v", "C4": "1",
    }


def test_longer_cycles_and_their_neighbours():
    cells = {f"A{i}": f"=A{i + 1}" for i in range(1, 30)}
    cells["A30"] = "=A1"
    cells.update({
        "B1": "=A15*2",
        "C1": "=D1", "D1": "=C1+E1", "E1": "=F1", "F1": "=E1", "G1": "=E1",
        "H1": "5", "I1": "=J1+H1", "J1": "=I1",
        "K1": "=L1", "L1": "=K1+M1", "M1": "=N1*2", "N1": "1",
    })
    expected = {f"A{i}": "#CYCLE!" for i in range(1, 31)}
    expected.update({
        "B1": "#CYCLE!",
        "C1": "#CYCLE!", "D1": "#CYCLE!", "E1": "#CYCLE!", "F1": "#CYCLE!", "G1": "#CYCLE!",
        "H1": "5", "I1": "#CYCLE!", "J1": "#CYCLE!",
        "K1": "#CYCLE!", "L1": "#CYCLE!", "M1": "2", "N1": "1",
    })
    assert evaluate(cells) == expected


def test_a_long_chain():
    cells = {}
    for i in range(99, 1, -1):
        cells[f"A{i}"] = f"=A{i - 1}+1"
    cells["A1"] = "1"
    cells["B1"] = "=A99*2"
    cells["C1"] = "=SUM(A1:A99)"
    cells["C2"] = "=AVERAGE(a99:a1)"
    out = evaluate(cells)
    assert out["A99"] == "99"
    assert out["A50"] == "50"
    assert out["B1"] == "198"
    assert out["C1"] == "4950"
    assert out["C2"] == "50"
    assert len(out) == 102


def test_spaces_and_case_in_formulas():
    cells = {
        "a1": "2", "B1": "= 1 + 2", "C1": "=sum( a1 , 2 )", "D1": "=\t1\t*\t2", "E1": '=  "a" & "b"  ',
        "F1": "=SUM(A1 : a1)", "G1": "=a1 <> 2", "H1": "=Max (A1, 3)",
    }
    assert evaluate(cells) == {
        "A1": "2", "B1": "3", "C1": "4", "D1": "2", "E1": "ab", "F1": "2", "G1": "0", "H1": "3",
    }


def test_malformed_formulas_show_parse_errors():
    cells = {
        "A1": "=", "A2": "=1+", "A3": "=SUM(1,)", "A4": '="abc', "A5": "=+1", "A6": "=TRUE", "A7": "=1 2",
        "A8": "==1", "A9": "=A1:5", "B1": "=A2+1", "B2": "=COUNT(A2)", "B3": "=IF(1, 2, A2)",
    }
    expected = {f"A{i}": "#PARSE!" for i in range(1, 10)}
    expected.update({"B1": "#PARSE!", "B2": "0", "B3": "2"})
    assert evaluate(cells) == expected


def literal_text(units, rng):
    """A raw cell text for a number, in one of several equivalent spellings."""
    sign = "-" if units < 0 or (units == 0 and rng.random() < 0.3) else ""
    whole, frac = divmod(abs(units), 10000)
    text = ("0" if rng.random() < 0.2 else "") + str(whole)
    digits = f"{frac:04d}"
    style = rng.randrange(3)
    if style == 0 and frac == 0:
        return sign + text
    if style == 1:
        digits = digits.rstrip("0") or "0"
    elif style == 2:
        digits += "0"
    return sign + text + "." + digits


def ref_text(name, rng):
    letter = name[0].lower() if rng.random() < 0.5 else name[0]
    return letter + ("0" if rng.random() < 0.2 else "") + name[1:]


def test_random_sheets_agree_with_a_direct_computation():
    rng = random.Random(2026)
    for _ in range(100):
        cells = []
        expected = {}
        values = {}
        literals = []
        for i in range(1, 9):
            name = f"A{i}"
            literals.append(name)
            if rng.random() < 0.15:
                cells.append((name, ""))
                values[name] = 0
                continue
            units = rng.randint(-100000, 100000)
            cells.append((name, literal_text(units, rng)))
            values[name] = units
            expected[name] = show(units)
        formulas = []
        for i in range(1, 13):
            name = f"B{i}"
            op1, op2 = rng.choice("+-*"), rng.choice("+-*")
            in_product = [op1 == "*", op1 == "*" or op2 == "*", op2 == "*"]
            operands = [rng.choice(literals if p else literals + formulas) for p in in_product]
            x, y, z = (values[o] for o in operands)
            if op2 == "*" and op1 != "*":
                result = apply(op1, x, mul_units(y, z))
            else:
                result = apply(op2, apply(op1, x, y), z)
            sp = [" " if rng.random() < 0.3 else "" for _ in range(4)]
            refs = [ref_text(o, rng) for o in operands]
            text = f"={refs[0]}{sp[0]}{op1}{sp[1]}{refs[1]}{sp[2]}{op2}{sp[3]}{refs[2]}"
            cells.append((name, text))
            values[name] = result
            expected[name] = show(result)
            formulas.append(name)
        rng.shuffle(cells)
        assert evaluate(dict(cells)) == expected, cells


ORDER_SHEET = {
    "A1": "=B1+1", "B1": "=COUNT(A1)", "C1": "=IF(1, 5, A1)", "D1": "=COUNT(A1:B1)+C1",
    "A2": "=A3*2", "A3": "=A2", "B2": "=IF(0, A2, 7)", "C2": "=A2&B2",
    "A4": "3", "B4": "=A4*2", "C4": "=B4+A4", "D4": "=SUM(A4:C4)",
    "A5": "=1/0", "B5": "=COUNT(A5, A4)", "C5": "=SUM(A4:B5)", "D5": "=IF(C5, 1, 2)",
    "E1": "=E2", "E2": "=E3", "E3": "=E1", "E4": "=COUNT(E1:E3)", "E5": "=E4+1",
    "F1": "=G1", "G1": "=H1", "H1": "x", "F2": '=F1&G1&"!"',
    "G2": "=IF(G3, G4, 0)", "G3": "1", "G4": "=G5", "G5": "", "G6": '=G2&"|"',
}

ORDER_EXPECTED = {
    "A1": "#CYCLE!", "B1": "#CYCLE!", "C1": "5", "D1": "5",
    "A2": "#CYCLE!", "A3": "#CYCLE!", "B2": "7", "C2": "#CYCLE!",
    "A4": "3", "B4": "6", "C4": "9", "D4": "18",
    "A5": "#DIV/0!", "B5": "1", "C5": "#DIV/0!", "D5": "#DIV/0!",
    "E1": "#CYCLE!", "E2": "#CYCLE!", "E3": "#CYCLE!", "E4": "0", "E5": "1",
    "F1": "x", "G1": "x", "H1": "x", "F2": "xx!",
    "G2": "0", "G3": "1", "G4": "0", "G6": "0|",
}


def test_the_result_does_not_depend_on_the_input_order():
    rng = random.Random(99)
    items = list(ORDER_SHEET.items())
    for _ in range(100):
        rng.shuffle(items)
        assert evaluate(dict(items)) == ORDER_EXPECTED, items
