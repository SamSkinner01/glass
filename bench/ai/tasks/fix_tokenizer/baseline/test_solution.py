import random

from lexer import Ident, LexError, LParen, Number, Op, RParen, Str, tokenize
from printer import render


def error_of(source):
    try:
        value = tokenize(source)
    except LexError as e:
        return (e.kind, e.position, e.char)
    raise AssertionError(f"tokenize({source!r}) returned {value!r} instead of raising")


def test_numbers_and_identifiers():
    assert tokenize('x1 + 42 * total_2') == [Ident(name='x1'), Op(symbol='+'), Number(text='42'), Op(symbol='*'), Ident(name='total_2')]
    assert tokenize('3.14 / 2') == [Number(text='3.14'), Op(symbol='/'), Number(text='2')]
    assert tokenize('0.5') == [Number(text='0.5')]
    assert tokenize('_tmp') == [Ident(name='_tmp')]
    assert tokenize('007') == [Number(text='007')]


def test_operators():
    assert tokenize('a <= b && c != d') == [Ident(name='a'), Op(symbol='<='), Ident(name='b'), Op(symbol='&&'), Ident(name='c'), Op(symbol='!='), Ident(name='d')]
    assert tokenize('== != <= >= && || + - * / % = ! < >') == [Op(symbol='=='), Op(symbol='!='), Op(symbol='<='), Op(symbol='>='), Op(symbol='&&'), Op(symbol='||'), Op(symbol='+'), Op(symbol='-'), Op(symbol='*'), Op(symbol='/'), Op(symbol='%'), Op(symbol='='), Op(symbol='!'), Op(symbol='<'), Op(symbol='>')]
    assert tokenize('a<=b') == [Ident(name='a'), Op(symbol='<='), Ident(name='b')]
    assert tokenize('x==-1') == [Ident(name='x'), Op(symbol='=='), Op(symbol='-'), Number(text='1')]
    assert tokenize('!done') == [Op(symbol='!'), Ident(name='done')]
    assert tokenize('a=!b') == [Ident(name='a'), Op(symbol='='), Op(symbol='!'), Ident(name='b')]


def test_parentheses_whitespace_and_comments():
    assert tokenize('(a + 1) # add one\n* b') == [LParen(), Ident(name='a'), Op(symbol='+'), Number(text='1'), RParen(), Op(symbol='*'), Ident(name='b')]
    assert tokenize('# only a comment') == []
    assert tokenize('') == []
    assert tokenize('x # trailing') == [Ident(name='x')]
    assert tokenize('  \t\n  y\r\n') == [Ident(name='y')]


def test_strings_and_escapes():
    assert tokenize('print("a \\"quoted\\" word" + "back\\\\slash")') == [Ident(name='print'), LParen(), Str(value='a "quoted" word'), Op(symbol='+'), Str(value='back\\slash'), RParen()]
    assert tokenize('"tab\\tline\\n"') == [Str(value='tab\tline\n')]
    assert tokenize('""') == [Str(value='')]
    assert tokenize('f("# not a comment")') == [Ident(name='f'), LParen(), Str(value='# not a comment'), RParen()]


def test_errors_report_the_first_problem_and_its_position():
    assert error_of('a & b') == ('unexpected_char', 2, '&')
    assert error_of('a | b') == ('unexpected_char', 2, '|')
    assert error_of('1.2.3') == ('unexpected_char', 3, '.')
    assert error_of('x = 12abc') == ('unexpected_char', 6, 'a')
    assert error_of('1.') == ('unexpected_char', 1, '.')
    assert error_of('.5') == ('unexpected_char', 0, '.')
    assert error_of('a.b') == ('unexpected_char', 1, '.')
    assert error_of('x = "open') == ('unterminated_string', 4, None)
    assert error_of('"bad \\q"') == ('bad_escape', 5, None)
    assert error_of('€') == ('unexpected_char', 0, '€')
    assert error_of('say("abc\\') == ('unterminated_string', 4, None)
    assert error_of('ok + "fine" + 3x') == ('unexpected_char', 15, 'x')


def test_render_writes_tokens_back_as_source():
    tokens = [Ident("a"), Op("<="), Str('x"y\\z\n'), Number("3.5"), LParen(), RParen()]
    assert render(tokens) == 'a <= "x\\"y\\\\z\\n" 3.5 ( )'
    assert render([]) == ""


def token_for(x, i):
    ops = ["+", "<=", "==", "!", "&&", "-", ">=", "||", "%"]
    names = ["a", "total", "x_1", "_tmp", "B2"]
    texts = ["", "hi", 'say "hi"', "back\\slash", "tab\there", "two\nlines"]
    n = (x % 1000 + 1000) % 1000
    k = (x % 7 + 7) % 7
    if k == 0:
        return Ident(names[i % len(names)])
    if k == 1:
        return Number(f"{n}")
    if k == 2:
        return Number(f"{n % 100}.5")
    if k == 3:
        return Op(ops[i % len(ops)])
    if k == 4:
        return Str(texts[i % len(texts)])
    if k == 5:
        return LParen()
    return RParen()


def test_rendered_tokens_tokenize_back_to_the_same_tokens():
    rng = random.Random(6)
    lists = [[], [0], [1], [3, 4, 2], list(range(40))]
    lists += [[rng.randrange(-10**6, 10**6) for _ in range(rng.randrange(0, 60))] for _ in range(95)]
    for xs in lists:
        tokens = [token_for(x, i) for i, x in enumerate(xs)]
        assert tokenize(render(tokens)) == tokens
