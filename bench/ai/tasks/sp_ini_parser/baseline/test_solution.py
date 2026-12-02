import random

from solution import IniError, lookup, parse_ini


def error_of(text):
    try:
        value = parse_ini(text)
    except IniError as e:
        return (e.kind, e.line)
    raise AssertionError(f"parse_ini({text!r}) returned {value!r} instead of raising")


def test_sections_keys_and_the_unnamed_section():
    text = "name = demo\n[server]\nhost = example.com\nport=8080\n[ client ]\nretries = 3"
    assert parse_ini(text) == {
        "": {"name": "demo"},
        "server": {"host": "example.com", "port": "8080"},
        "client": {"retries": "3"},
    }


def test_comments_blank_lines_and_surrounding_whitespace():
    text = "; top comment\n\n  # indented comment\n[a]\n  key   =   spaced value  \n\t\n"
    assert parse_ini(text) == {"a": {"key": "spaced value"}}


def test_values_are_kept_verbatim_except_for_surrounding_quotes():
    text = (
        '[q]\nmotd = "  hello # world  "\nempty = ""\none = "\nmixed = "a" b\n'
        "path = /tmp ; not a comment\nurl = a=b"
    )
    assert parse_ini(text) == {
        "q": {
            "motd": "  hello # world  ",
            "empty": "",
            "one": '"',
            "mixed": '"a" b',
            "path": "/tmp ; not a comment",
            "url": "a=b",
        },
    }


def test_repeated_keys_replace_repeated_sections_merge():
    text = "[a]\nx=1\n[b]\ny=2\n[a]\nx=3\nz=4\n"
    assert parse_ini(text) == {"a": {"x": "3", "z": "4"}, "b": {"y": "2"}}


def test_empty_sections_are_kept_the_unnamed_one_only_when_it_has_keys():
    assert parse_ini("[empty]\n[a]\nk=v") == {"empty": {}, "a": {"k": "v"}}
    assert parse_ini("") == {}
    assert parse_ini("; only a comment\n\n") == {}


def test_windows_line_endings():
    assert parse_ini("a=1\r\nb=2\r\n[s]\r\nc = 3\r\n") == {"": {"a": "1", "b": "2"}, "s": {"c": "3"}}


def test_names_are_case_sensitive_and_may_contain_spaces():
    assert parse_ini("[A]\nKey=1\n[a]\nkey=2") == {"A": {"Key": "1"}, "a": {"key": "2"}}
    assert parse_ini("[server one]\nhost name = x") == {"server one": {"host name": "x"}}


def test_section_header_errors():
    assert error_of("[a\nk=v") == ("bad_section", 1)
    assert error_of("[]") == ("bad_section", 1)
    assert error_of("[  ]") == ("bad_section", 1)
    assert error_of("[a]\nk=v\n[b]]x") == ("bad_section", 3)
    assert error_of("[a]\n\n\n[b") == ("bad_section", 4)


def test_key_errors():
    assert error_of("k=v\njust words") == ("missing_equals", 2)
    assert error_of("x]") == ("missing_equals", 1)
    assert error_of("  = v") == ("empty_key", 1)


def test_the_first_error_wins():
    assert error_of("ok=1\n=x\n[bad") == ("empty_key", 2)


def test_lookup():
    ini = parse_ini("top=1\n[s]\nk=v")
    assert lookup(ini, section="s", key="k") == "v"
    assert lookup(ini, section="", key="top") == "1"
    assert lookup(ini, section="s", key="top") is None
    assert lookup(ini, section="missing", key="k") is None


def test_every_generated_key_is_found():
    rng = random.Random(7)
    cases = [(0, 0), (7, 7), (0, 7), (7, 0)] + [(rng.randrange(8), rng.randrange(8)) for _ in range(96)]
    for sections, keys in cases:
        text = ""
        for s in range(sections):
            text += f"[s{s}]\n"
            for k in range(keys):
                text += f"  k{k} = {s * 100 + k}  \n"
        ini = parse_ini(text)
        assert len(ini) == sections
        for s in range(sections):
            for k in range(keys):
                assert lookup(ini, section=f"s{s}", key=f"k{k}") == str(s * 100 + k)


def test_quoted_values_come_back_unchanged():
    rng = random.Random(8)
    pool = 'aZ9 \t"=;#[]é😀\x00'
    cases = ["", " ", '"', '""', "  padded  ", "#;[x]="]
    cases += ["".join(rng.choice(pool) for _ in range(rng.randrange(k % 20 + 1))) for k in range(94)]
    for value in cases:
        assert parse_ini('k = "' + value + '"') == {"": {"k": value}}
