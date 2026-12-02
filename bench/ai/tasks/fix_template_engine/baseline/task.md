# Fix the template engine

The package below is a small text template engine. Users have reported wrong output. Find and fix the bugs so that everything behaves as described here. Keep all signatures as they are.

The code is split across nine modules:

- `source.py`: `Pos` (a line and column) and `advance`.
- `errors.py`: the `TemplateError` exception (with `kind`, `pos` and `details`) and `explain(error) -> str`.
- `value.py`: the value dataclasses `Text`, `Number`, `Flag`, `Items`, `Record`, `to_text`, `truthy` and `from_json(text) -> Value`, which raises `ValueError`.
- `context.py`: `Context`, the values a template can see while it renders, with `lookup`.
- `lexer.py`: the tokens and `tokenize`, which splits the source into text and tags.
- `filters.py`: the filter dataclasses, `Piece`, `parse_filter`, `apply` and `html_escape`.
- `parser.py`: the nodes, `parse` and `parse_path`.
- `renderer.py`: `render_nodes`.
- `template.py`: `Template`, `compile_template(source) -> Template` and `render(template, data) -> str`, which raise `TemplateError`, and `render_string(source, data) -> str`, which raises `ValueError`.

## Intended behavior

**Tags.** A template is text with tags in it. A tag runs from `{{` to the next `}}`, and the text inside is trimmed of surrounding whitespace.

- If the trimmed text starts with `!`, the tag is a comment and produces nothing. A comment may span lines, and it ends at the first `}}`.
- `{{#name}}` opens a section, `{{^name}}` opens an inverted section, and `{{/name}}` closes the section opened last. The name is the text after the `#`, `^` or `/`, trimmed.
- Any other tag is a variable: a name followed by any number of filters, separated by `|`, each trimmed: `{{ user.name | trim | upper }}`.
- `\{{` is a literal `{{` in the output: the backslash is dropped and no tag starts there. A `\` anywhere else is an ordinary character, and so is `}}` outside a tag. All other text is copied as it is.

**Names.** A name is `.`, meaning the innermost value, or one or more parts joined by `.` (`user.address.city`), each part an ASCII letter or `_` followed by ASCII letters, digits and `_`.

**Lookup.** While rendering, a template sees a stack of values: the data given to `render`, then the value of each section it is inside, innermost last. To look up a name, its first part is searched for from the innermost value outward: the first value that is a record with a field of that name gives the value (values that aren't records are skipped). Each later part must be a field of the value found so far; if it isn't, the name has no value, and the lookup does not fall back to outer values. `.` is the innermost value.

**Variables.** A variable's value is turned into text: text as it is, a number in decimal, a flag as `true` or `false`. A list or a record is a `"not_text"` error. A name with no value is a `"missing"` error, unless the variable has a `default` filter, in which case it starts as empty text. Then the filters run from left to right:

- `upper` and `lower` change the case; `trim` removes surrounding whitespace.
- `default:TEXT` replaces empty text with TEXT, which is the rest of the filter after `default:`, trimmed.
- `escape` HTML-escapes the text: `&`, `<`, `>`, `"` and `'` become `&amp;`, `&lt;`, `&gt;`, `&quot;` and `&#39;`.
- `raw` leaves the text as it is.
- Any other filter, including `default` without a `:`, is an `"unknown_filter"` error.

Finally the text is HTML-escaped, unless an `escape` or `raw` filter ran anywhere in the chain. So `{{ note }}` and `{{ note | escape }}` give the same output, `{{ note | raw }}` isn't escaped, and `{{ note | escape | escape }}` escapes twice.

**Sections.** `{{#name}}...{{/name}}` renders its contents:

- for a list, once per item, in order, with the item as the innermost value (nothing for an empty list);
- for any other truthy value, once, with that value as the innermost value;
- for a falsy value, or a name with no value, not at all (this is not an error).

`false`, empty text, `0` and empty lists are falsy; everything else, every record included, is truthy. An inverted section `{{^name}}...{{/name}}` renders its contents once, without adding a value to the stack, when the name has no value or a falsy one, and not at all otherwise.

**Positions and errors.** Every `TemplateError` carries a `pos`: the line and column of the `{{` of the tag it is about (for `"unclosed"`, the opening tag of the section). Lines and columns count from 1. A column counts characters, not bytes. Every character of the source counts, including the characters of comments, and a newline starts the next line at column 1. Compiling raises the first of these problems in the source (the kind, then its `details`):

- `"unclosed_tag"`: a `{{` with no `}}` after it.
- `"empty_tag"`: a tag with only whitespace inside.
- `"bad_name"` (`name`): a section or variable whose name, as written and trimmed, isn't a valid name.
- `"unknown_filter"` (`name`).
- `"mismatched"` (`expected`, `found`): a closing tag whose name isn't written the same as the name of the section opened last.
- `"stray"` (`name`): a closing tag with no section open.
- `"unclosed"` (`name`): a section still open at the end of the template (the one opened last).

Rendering stops at the first `"missing"` or `"not_text"` error (`name`). `explain` gives `"LINE:COLUMN: message"`, for example ``"2:23: no value for `missing`"``, and `render_string` raises `ValueError` with that text.

**Data.** `from_json` turns JSON strings, booleans, arrays and objects into `Text`, `Flag`, `Items` and `Record`, and whole numbers into `Number`; `null` and fractional numbers raise `ValueError`.

## Reported problems

1. The template text `Type \{{ name }} to insert a name.` (with any data) renders as `Type {{{ name }} to insert a name.`
2. With the data `{"name": "Shop", "items": [{"name": "Tea"}, {"name": "Cake"}]}` (from `from_json`), the template `{{#items}}{{name}}, {{/items}}` renders as `Shop, Shop, `.
3. With the data `{"note": "Fish & Chips"}`, the template `<p>{{ note | escape }}</p>` renders as `<p>Fish &amp;amp; Chips</p>`.

There may be more than one bug behind these reports, and the reports may not show every bug. The hidden tests call `compile_template`, `render`, `render_string`, `explain` and `from_json`, compare a `TemplateError`'s `kind`, `pos` and `details`, and import `TemplateError` and `explain` from `errors`, `Pos` from `source`, and `Flag`, `Items`, `Number`, `Record`, `Text` from `value`. Reply with every file you change, in full.
