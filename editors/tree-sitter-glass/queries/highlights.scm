; Glass syntax highlighting (nvim-treesitter capture names).
;
; Neovim gives the *last* matching pattern priority; some other tree-sitter hosts
; use the first. Patterns that could overlap are made disjoint with predicates
; where that is cheap; elsewhere general patterns come first and specific ones
; later, which is the Neovim convention.
;
; Effects. `@function.call.effectful` marks calls that are effectful by
; construction: `print`/`eprint` and functions of the effectful std modules
; (`fs.read_text(...)`, `http.get(...)`, `time.now()`, ...). It falls back to
; `@function.call`; give it its own style to see at a glance where a function
; touches the outside world. This is a syntactic approximation: the language
; server's semantic tokens carry the exact `effectful` modifier. The effects
; listed in a `uses` clause are `@attribute.builtin`.

; ---------------------------------------------------------------------------
; Comments
; ---------------------------------------------------------------------------

(comment) @comment @spell

(doc_comment) @comment.documentation @spell

; ---------------------------------------------------------------------------
; Identifiers (general first)
; ---------------------------------------------------------------------------

((identifier) @variable
  (#match? @variable "^[a-z_]"))

((identifier) @constant
  (#match? @constant "^[A-Z][A-Z0-9_]*$"))

; A capitalized name in an expression is a type (`Point.origin()`) or, for the
; prelude constructors, a value.
((identifier) @type
  (#match? @type "^[A-Z][A-Za-z0-9]*[a-z][A-Za-z0-9]*$")
  (#not-any-of? @type "Some" "None" "Ok" "Err"))

((identifier) @constructor
  (#any-of? @constructor "Some" "None" "Ok" "Err"))

(self) @variable.builtin

; `result` and `old` are keywords only inside `ensures`.
(ensures_clause
  (identifier) @variable.builtin
  (#eq? @variable.builtin "result"))

(ensures_clause
  (_
    (identifier) @variable.builtin
    (#eq? @variable.builtin "result")))

(ensures_clause
  (_
    (_
      (identifier) @variable.builtin
      (#eq? @variable.builtin "result"))))

(ensures_clause
  (_
    (_
      (_
        (identifier) @variable.builtin
        (#eq? @variable.builtin "result")))))

(ensures_clause
  (_
    (call_expression
      function: (identifier) @function.builtin
      (#eq? @function.builtin "old"))))

(ensures_clause
  (_
    (_
      (call_expression
        function: (identifier) @function.builtin
        (#eq? @function.builtin "old")))))

; ---------------------------------------------------------------------------
; Types
; ---------------------------------------------------------------------------

((type_identifier) @type.builtin
  (#any-of? @type.builtin
    "Int" "Float" "Bool" "Char" "String" "Bytes" "List" "Map" "Set" "Option" "Result"
    "Task" "Atom" "Self"))

((type_identifier) @type
  (#not-any-of? @type
    "Int" "Float" "Bool" "Char" "String" "Bytes" "List" "Map" "Set" "Option" "Result"
    "Task" "Atom" "Self"))

(struct_item
  name: (type_identifier) @type.definition)

(enum_item
  name: (type_identifier) @type.definition)

(type_parameter
  name: (type_identifier) @type.definition)

(trait_bounds
  (type_identifier) @type.builtin)

(unit_type) @type.builtin

(scoped_type_identifier
  path: (identifier) @module)

(scoped_type_identifier
  path: (scoped_identifier
    (identifier) @module))

; ---------------------------------------------------------------------------
; Modules and imports
; ---------------------------------------------------------------------------

(use_declaration
  path: (identifier) @module)

(use_declaration
  path: (scoped_identifier
    name: (identifier) @module))

(use_declaration
  path: (scoped_identifier
    path: (identifier) @module))

(use_declaration
  path: (scoped_identifier
    path: (scoped_identifier
      (identifier) @module)))

(use_list
  (identifier) @variable)

(use_list
  ((identifier) @type
    (#match? @type "^[A-Z]")))

(use_as_clause
  name: (identifier) @variable)

(use_as_clause
  alias: (identifier) @variable)

; std modules used as a call receiver: `json.decode(...)`, `fs.read_text(...)`.
(field_expression
  value: (identifier) @module
  (#any-of? @module
    "io" "fs" "env" "proc" "json" "csv" "cli" "http" "net" "sync" "time" "random" "regex"
    "math"))

; ---------------------------------------------------------------------------
; Definitions
; ---------------------------------------------------------------------------

(source_file
  (function_item
    name: (identifier) @function))

(source_file
  (function_signature
    name: (identifier) @function))

(impl_body
  (function_item
    name: (identifier) @function.method))

(impl_body
  (function_signature
    name: (identifier) @function.method))

(const_item
  name: (identifier) @constant)

(parameter
  name: (identifier) @variable.parameter)

(lambda_parameter
  name: (identifier) @variable.parameter)

(test_input
  name: (identifier) @variable.parameter)

(field_declaration
  name: (field_identifier) @variable.member)

(enum_variant
  name: (identifier) @constructor)

(test_item
  name: (_) @string.special)

; Wire names: `as "createdAt"`.
(wire_name
  name: (_) @string.special)

; ---------------------------------------------------------------------------
; Fields, calls and constructors (specific; after the general rules)
; ---------------------------------------------------------------------------

((field_expression
  field: (field_identifier) @variable.member)
  (#match? @variable.member "^[a-z_]"))

((field_expression
  field: (field_identifier) @constant)
  (#match? @constant "^[A-Z][A-Z0-9_]*$"))

(field_expression
  field: (integer_literal) @variable.member)

(field_initializer
  field: (field_identifier) @variable.member)

(shorthand_field_initializer
  (identifier) @variable.member)

(field_pattern
  name: (field_identifier) @variable.member)

; Calls.
((call_expression
  function: (identifier) @function.call)
  (#match? @function.call "^[a-z_]")
  (#not-any-of? @function.call "print" "eprint" "panic" "todo" "assert" "dbg"))

((call_expression
  function: (identifier) @function.builtin)
  (#any-of? @function.builtin "panic" "todo" "assert" "dbg"))

((call_expression
  function: (field_expression
    value: (_) @_receiver
    field: (field_identifier) @function.method.call))
  (#match? @function.method.call "^[a-z_]")
  (#not-any-of? @_receiver "io" "fs" "env" "proc" "http" "net" "random"))

; Variant constructors: `Shape.Circle(radius: 1.0)`, `Shape.Empty`.
((field_expression
  field: (field_identifier) @constructor)
  (#match? @constructor "^[A-Z][A-Za-z0-9]*[a-z][A-Za-z0-9]*$"))

; Struct literals name a type: `Point { x, y }`, `http.Response { ... }`.
(struct_expression
  name: (identifier) @type)

(struct_expression
  name: (field_expression
    field: (field_identifier) @type))

; Effectful calls (see the note at the top).
((call_expression
  function: (identifier) @function.call.effectful)
  (#any-of? @function.call.effectful "print" "eprint"))

((call_expression
  function: (field_expression
    value: (identifier) @_module
    field: (field_identifier) @function.call.effectful))
  (#any-of? @_module "io" "fs" "env" "proc" "http" "net" "random"))

((call_expression
  function: (field_expression
    value: (identifier) @_module
    field: (field_identifier) @function.call.effectful))
  (#eq? @_module "time")
  (#any-of? @function.call.effectful "now" "unix_ms" "sleep"))

((call_expression
  function: (field_expression
    value: (identifier) @_module
    field: (field_identifier) @function.call.effectful))
  (#eq? @_module "cli")
  (#eq? @function.call.effectful "parse"))

; Effects in `uses` clauses.
(effect) @attribute.builtin

; ---------------------------------------------------------------------------
; Patterns
; ---------------------------------------------------------------------------

(variant_pattern
  type: (identifier) @constructor)

(variant_pattern
  type: (scoped_identifier
    name: (identifier) @constructor))

(variant_pattern
  type: (scoped_identifier
    path: (identifier) @type))

(match_pattern
  (scoped_identifier
    name: (identifier) @constructor))

(match_pattern
  (scoped_identifier
    path: (identifier) @type))

(variant_pattern
  (scoped_identifier
    name: (identifier) @constructor))

(wildcard_pattern) @character.special

(remaining_field_pattern) @punctuation.special

; ---------------------------------------------------------------------------
; Literals
; ---------------------------------------------------------------------------

(integer_literal) @number

(float_literal) @number.float

(boolean_literal) @boolean

(char_literal) @character

(string_literal
  "\"" @string)

(multiline_string_literal
  "\"\"\"" @string)

(string_content) @string

(raw_string_literal) @string

(escape_sequence) @string.escape

; ---------------------------------------------------------------------------
; Keywords
; ---------------------------------------------------------------------------

[
  "let"
  "const"
  "struct"
  "enum"
  "impl"
  "test"
  "as"
] @keyword

"fn" @keyword.function

[
  "requires"
  "ensures"
] @keyword.debug

"uses" @keyword.modifier

[
  (visibility_modifier)
  (mutable_specifier)
] @keyword.modifier

[
  "if"
  "else"
  "match"
] @keyword.conditional

[
  "for"
  "while"
  (break_expression)
  (continue_expression)
] @keyword.repeat

(for_statement
  "in" @keyword.repeat)

(test_item
  "for" @keyword)

(test_input
  "in" @keyword)

"return" @keyword.return

"use" @keyword.import

(use_as_clause
  "as" @keyword.import)


[
  "scope"
  "spawn"
] @keyword.coroutine

; ---------------------------------------------------------------------------
; Operators and punctuation
; ---------------------------------------------------------------------------

[
  "+"
  "-"
  "*"
  "/"
  "%"
  "=="
  "!="
  "<"
  "<="
  ">"
  ">="
  "&&"
  "||"
  "!"
  "&"
  "|"
  "^"
  "<<"
  ">>"
  ".."
  "..="
  "="
  "+="
  "-="
  "*="
  "/="
  "%="
  "&="
  "|="
  "^="
  "<<="
  ">>="
  "?"
  "=>"
  "->"
] @operator

[
  "("
  ")"
  "["
  "]"
  "{"
  "}"
] @punctuation.bracket

[
  ","
  "."
  ":"
  ";"
] @punctuation.delimiter

; Overrides of the punctuation and operator rules above.
(interpolation
  "${" @punctuation.special
  "}" @punctuation.special)

(negative_literal
  "-" @number)
