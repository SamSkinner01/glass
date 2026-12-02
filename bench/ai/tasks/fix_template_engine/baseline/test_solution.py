import random

from errors import TemplateError, explain
from source import Pos
from template import compile_template, render, render_string
from value import Flag, Items, Number, Record, Text, from_json


def data(json_text):
    return from_json(json_text)


def run(source, json_text):
    return render_string(source, data(json_text))


def run_error(source, json_text):
    try:
        value = render_string(source, data(json_text))
    except ValueError as e:
        return str(e)
    raise AssertionError(f"render_string({source!r}) returned {value!r} instead of raising")


def error_of(source, json_text):
    try:
        value = render(compile_template(source), data(json_text))
    except TemplateError as e:
        return e
    raise AssertionError(f"{source!r} rendered {value!r} instead of raising")


def key(error):
    return (error.kind, error.pos, error.details)


def escaped(text):
    return (text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
            .replace('"', "&quot;").replace("'", "&#39;"))


def test_variables_and_plain_text():
    assert run("Hello, {{name}}!", '{"name": "Ada"}') == "Hello, Ada!"
    assert run("[{{   name   }}]", '{"name": "Ada"}') == "[Ada]"
    assert run("{{n}} {{f}} {{t}}", '{"n": -42, "f": false, "t": true}') == "-42 false true"
    assert run("a } b }} c {", "{}") == "a } b }} c {"
    assert run("", "{}") == ""
    assert run("line 1\nline 2 {{x}}\n", '{"x": 1}') == "line 1\nline 2 1\n"


def test_dotted_names():
    json_text = '{"user": {"name": "Ada", "address": {"city": "London"}}, "item": {"user": {"id": 1}}}'
    assert run("{{user.name}} in {{user.address.city}}", json_text) == "Ada in London"
    assert key(error_of("{{user.email}}", json_text)) == ("missing", Pos(1, 1), {"name": "user.email"})
    assert key(error_of("x {{user.name.first}}", json_text)) == ("missing", Pos(1, 3), {"name": "user.name.first"})
    # Inside `item`, `user` is item.user, which has no `name`; the outer user.name isn't used.
    assert key(error_of("{{#item}}{{user.name}}{{/item}}", json_text)) == ("missing", Pos(1, 10), {"name": "user.name"})
    assert run("{{#item}}{{user.id}}{{/item}}", json_text) == "1"


def test_variables_are_html_escaped():
    link = Record(fields={"x": Text(value="<a href=\"/\">Tom & Jerry's</a>")})
    expected = "<p>&lt;a href=&quot;/&quot;&gt;Tom &amp; Jerry&#39;s&lt;/a&gt;</p>"
    assert render_string("<p>{{x}}</p>", link) == expected


def test_escape_and_raw_filters():
    json_text = '{"note": "Fish & Chips"}'
    assert run("{{ note | escape }}", json_text) == "Fish &amp; Chips"
    assert run("{{ note }}", json_text) == "Fish &amp; Chips"
    assert run("{{ note | raw }}", json_text) == "Fish & Chips"
    assert run("{{ note | escape | upper }}", json_text) == "FISH &AMP; CHIPS"
    assert run("{{ note | upper | escape }}", json_text) == "FISH &amp; CHIPS"
    assert run("{{ note | escape | escape }}", json_text) == "Fish &amp;amp; Chips"
    assert run("{{ note | raw | escape }}", json_text) == "Fish &amp; Chips"


def test_other_filters():
    json_text = '{"name": "  Ada Lovelace  ", "empty": "", "zero": 0}'
    assert run("[{{name | trim | upper}}]", json_text) == "[ADA LOVELACE]"
    assert run("[{{name|lower}}]", json_text) == "[  ada lovelace  ]"
    assert run("{{empty | default:nobody}}", json_text) == "nobody"
    assert run("{{missing | default: someone else }}", json_text) == "someone else"
    assert run("{{zero | default:none}}", json_text) == "0"
    assert run("{{missing | upper | default:x}}", json_text) == "x"
    assert run("{{missing | default:<b>}}", json_text) == "&lt;b&gt;"
    shout = error_of("{{name | shout}}", json_text)
    assert key(shout) == ("unknown_filter", Pos(1, 1), {"name": "shout"})
    assert explain(shout) == "1:1: unknown filter `shout`"
    assert key(error_of("ab{{name | default}}", json_text)) == ("unknown_filter", Pos(1, 3), {"name": "default"})


def test_literal_braces():
    assert run("Type \\{{ name }} to insert a name.", "{}") == "Type {{ name }} to insert a name."
    assert run("\\{{{{x}}", '{"x": 1}') == "{{1"
    assert run("\\{{name}} is {{name}}", '{"name": "Ada"}') == "{{name}} is Ada"
    assert run("a \\ b \\{ c", "{}") == "a \\ b \\{ c"
    assert run("\\\\{{x}}", "{}") == "\\{{x}}"
    assert run("end \\{{", "{}") == "end {{"
    assert key(error_of("\\{{ x }} {{ y }}", "{}")) == ("missing", Pos(1, 10), {"name": "y"})


def test_sections_over_lists():
    shop = '{"items": [{"name": "Tea"}, {"name": "Cake"}]}'
    assert run("{{#items}}<li>{{name}}</li>{{/items}}", shop) == "<li>Tea</li><li>Cake</li>"
    assert run("{{#tags}}{{.}},{{/tags}}", '{"tags": ["a", "b", "c"]}') == "a,b,c,"
    assert run("before{{#items}}x{{/items}}after", '{"items": []}') == "beforeafter"
    assert run("{{#rows}}[{{#.}}{{.}}{{/.}}]{{/rows}}", '{"rows": [[1, 2], [3]]}') == "[12][3]"
    assert run("{{#nothing}}x{{/nothing}}", "{}") == ""


def test_nested_sections_look_in_the_innermost_value_first():
    shop = '{"name": "Shop", "items": [{"name": "Tea"}, {"name": "Cake"}]}'
    assert run("{{#items}}{{name}}, {{/items}}", shop) == "Tea, Cake, "
    corner = '{"shop": "Corner", "items": [{"name": "Tea"}]}'
    assert run("{{#items}}{{name}} at {{shop}}{{/items}}", corner) == "Tea at Corner"
    groups = '{"label": "root", "groups": [{"label": "g1", "members": [{"label": "m1"}, {"id": 2}]}]}'
    assert run("{{#groups}}{{#members}}{{label}};{{/members}}{{/groups}}", groups) == "m1;g1;"
    assert run("{{#tags}}{{.}}-{{name}}{{/tags}}", '{"name": "Shop", "tags": ["x"]}') == "x-Shop"
    deep = '{"a": {"v": 1, "b": {"v": 2, "c": {"w": 3}}}}'
    assert run("{{#a}}{{#b}}{{#c}}{{v}}{{w}}{{/c}}{{/b}}{{v}}{{/a}}", deep) == "231"


def test_sections_over_other_values():
    assert run("{{#user}}Hi {{name}}{{/user}}", '{"user": {"name": "Ada"}}') == "Hi Ada"
    assert run("{{#user}}yes{{/user}}", '{"user": {}}') == "yes"
    assert run("{{#on}}A{{.}}{{/on}}{{#off}}B{{/off}}", '{"on": true, "off": false}') == "Atrue"
    assert run("{{#t}}[{{.}}]{{/t}}{{#e}}[{{.}}]{{/e}}", '{"t": "hi", "e": ""}') == "[hi]"
    assert run("{{#n}}{{.}}{{/n}}{{#z}}zero{{/z}}", '{"n": 3, "z": 0}') == "3"


def test_inverted_sections():
    json_text = '{"items": [], "on": true, "off": false, "t": "", "n": 0, "r": {}, "name": "outer"}'
    assert run("{{^items}}none{{/items}}", json_text) == "none"
    assert run("{{^missing}}m{{/missing}}", json_text) == "m"
    assert run("{{^on}}x{{/on}}{{^off}}o{{/off}}", json_text) == "o"
    assert run("{{^t}}t{{/t}}{{^n}}n{{/n}}{{^r}}r{{/r}}", json_text) == "tn"
    assert run("{{^items}}{{name}}{{/items}}", json_text) == "outer"
    assert run("{{^items}}{{/items}}", '{"items": [1]}') == ""


def test_comments():
    assert run("a{{! hidden }}b", "{}") == "ab"
    assert run("a{{!\nmulti\nline\n}}b", "{}") == "ab"
    assert run("{{  ! spaced }}x", "{}") == "x"
    assert run("a{{! {{ not a tag }}b", "{}") == "ab"
    assert key(error_of("x {{! never closed", "{}")) == ("unclosed_tag", Pos(1, 3), {})


def test_positions_after_a_multi_line_comment():
    after = error_of("{{! a note\n    over two lines }} {{ missing }}", "{}")
    assert key(after) == ("missing", Pos(2, 23), {"name": "missing"})
    assert explain(after) == "2:23: no value for `missing`"
    assert key(error_of("{{!\n}}{{x}}", "{}")) == ("missing", Pos(2, 3), {"name": "x"})
    assert key(error_of("ab {{! one\ntwo\nthree }}{{#open}}", "{}")) == ("unclosed", Pos(3, 9), {"name": "open"})
    assert key(error_of("{{! one\ntwo }}\n\n  {{^a}}{{/b}}", "{}")) == (
        "mismatched", Pos(4, 9), {"expected": "a", "found": "b"})
    assert key(error_of("{{! one line }} {{ y }}", "{}")) == ("missing", Pos(1, 17), {"name": "y"})


def test_error_positions():
    assert key(error_of("Hello\n  {{ user.name }}", "{}")) == ("missing", Pos(2, 3), {"name": "user.name"})
    assert key(error_of("ab\ncd {{#items}}\n{{/item}}", "{}")) == (
        "mismatched", Pos(3, 1), {"expected": "items", "found": "item"})
    assert key(error_of("héllo {{x}}", "{}")) == ("missing", Pos(1, 7), {"name": "x"})
    assert key(error_of("\t{{x}}", "{}")) == ("missing", Pos(1, 2), {"name": "x"})
    assert key(error_of("{{a}} {{b}}", "{}")) == ("missing", Pos(1, 1), {"name": "a"})


def test_syntax_errors():
    unclosed_tag = error_of("a {{ b", "{}")
    assert key(unclosed_tag) == ("unclosed_tag", Pos(1, 3), {})
    assert explain(unclosed_tag) == "1:3: `{{` is never closed"
    empty = error_of("x{{ }}", "{}")
    assert key(empty) == ("empty_tag", Pos(1, 2), {})
    assert explain(empty) == "1:2: empty tag"
    for bad in ["1x", "user..name", "a b", "x.", "a-b"]:
        assert key(error_of(f"{{{{ {bad} }}}}", "{}")) == ("bad_name", Pos(1, 1), {"name": bad})
    assert key(error_of("{{#}}", "{}")) == ("bad_name", Pos(1, 1), {"name": ""})
    section = error_of("{{#items | upper}}", "{}")
    assert key(section) == ("bad_name", Pos(1, 1), {"name": "items | upper"})
    assert explain(section) == "1:1: invalid name `items | upper`"
    crossed = error_of("{{#a}}{{#b}}{{/a}}{{/b}}", "{}")
    assert key(crossed) == ("mismatched", Pos(1, 13), {"expected": "b", "found": "a"})
    assert explain(crossed) == "1:13: expected `{{/b}}`, found `{{/a}}`"
    stray = error_of("x{{/items}}", "{}")
    assert key(stray) == ("stray", Pos(1, 2), {"name": "items"})
    assert explain(stray) == "1:2: `{{/items}}` closes nothing"
    assert key(error_of("{{#a}}{{#b}}{{/b}}", "{}")) == ("unclosed", Pos(1, 1), {"name": "a"})
    inner = error_of("{{#a}}\n  {{^b}}", "{}")
    assert key(inner) == ("unclosed", Pos(2, 3), {"name": "b"})
    assert explain(inner) == "2:3: section `b` is never closed"
    assert run("{{# items }}x{{/ items }}", '{"items": [1]}') == "x"
    try:
        compile_template("{{#a}}")
    except TemplateError:
        pass
    else:
        raise AssertionError("compile_template accepted an unclosed section")


def test_render_errors():
    json_text = '{"items": [1], "user": {"name": "Ada"}}'
    items = error_of("{{items}}", json_text)
    assert key(items) == ("not_text", Pos(1, 1), {"name": "items"})
    assert explain(items) == "1:1: `items` is a list or a record, not text"
    assert key(error_of("{{user}}", json_text)) == ("not_text", Pos(1, 1), {"name": "user"})
    assert key(error_of("{{.}}", json_text)) == ("not_text", Pos(1, 1), {"name": "."})
    assert run_error("{{x}}", json_text) == "1:1: no value for `x`"


def test_values_from_json():
    expected = Record(fields={"a": Items(items=[Number(value=1), Flag(value=True), Text(value="x"),
                                                Record(fields={"b": Number(value=-2)})])})
    assert from_json('{"a": [1, true, "x", {"b": -2}]}') == expected
    assert from_json("3.0") == Number(value=3)
    for text, message in [("2.5", "2.5 is not a whole number"), ("null", "null is not supported"),
                          ("[1, null]", None), ("{", None)]:
        try:
            value = from_json(text)
        except ValueError as e:
            if message is not None:
                assert str(e) == message
        else:
            raise AssertionError(f"from_json({text!r}) returned {value!r} instead of raising")


def test_a_compiled_template_renders_with_different_data():
    source = "{{#people}}{{name}} ({{age | default:?}})\n{{/people}}{{^people}}nobody{{/people}}"
    compiled = compile_template(source)
    people = data('{"people": [{"name": "Ada", "age": 36}, {"name": "Alan"}]}')
    assert render(compiled, people) == "Ada (36)\nAlan (?)\n"
    assert render(compiled, data('{"people": []}')) == "nobody"
    try:
        render(compiled, data('{"people": [{"age": 1}]}'))
    except TemplateError as e:
        assert key(e) == ("missing", Pos(1, 12), {"name": "name"})
    else:
        raise AssertionError("rendering without a name succeeded")


ALPHABET = "ab Z{}\\&<>\"'\n\t.|!#^/é😀 "
EDGE_TEXTS = ["", "a", "{", "}", "}}", "\\", "\\{", "&<>\"'", "é\n\t", "😀", "{ }", "x{"]


def random_texts(seed):
    rng = random.Random(seed)
    return EDGE_TEXTS + ["".join(rng.choice(ALPHABET) for _ in range(rng.randrange(0, 30))) for _ in range(88)]


def test_text_without_tags_renders_unchanged():
    for text in random_texts(3):
        if "{{" in text:
            continue
        assert render_string(text, Record(fields={})) == text


def test_variables_escape_once():
    for text in random_texts(4):
        one = Record(fields={"x": Text(value=text)})
        assert render_string("{{x}}", one) == escaped(text)
        assert render_string("{{x | escape}}", one) == escaped(text)
        assert render_string("{{x | raw}}", one) == text
        assert render_string("<{{x | escape | raw}}>", one) == f"<{escaped(text)}>"
