/**
 * @file Tree-sitter grammar for Glass (https://github.com/…/glass), an AI-first language.
 *
 * The normative grammar is `grammar/glass.ebnf`; this grammar must agree with it
 * (PROMPT.md §7). `scripts/conformance.py` compares the two parsers on a corpus.
 *
 * Statement-ending newlines (PROMPT.md §4.1, decision D1) are produced by the
 * external scanner in `src/scanner.c`:
 *   - `_newline` is only *valid* where a statement or top-level item may end, so a
 *     newline inside `(`/`[`, struct-literal braces, item headers, or after a binary
 *     operator, `,`, `=`, `=>` or `->` is never a terminator (rules a and b);
 *   - where it is valid, the scanner looks at the next non-blank, non-comment line
 *     and suppresses the terminator if that line starts with `.`, `else`, or a binary
 *     operator other than `-` (rule c).
 * The scanner also lexes string contents (so `${` interpolation and `"""` strings
 * work) and the end of a body-less function signature (`glass outline` syntax).
 */

/* eslint-disable arrow-parens, camelcase, max-len */
// @ts-check

const PREC = {
  lambda: -1,
  jump: 0, // return, spawn
  or: 1,
  and: 2,
  compare: 3,
  range: 4,
  bitor: 5,
  bitxor: 6,
  bitand: 7,
  shift: 8,
  additive: 9,
  multiplicative: 10,
  unary: 11,
  postfix: 12,
};

const ASSIGNMENT_OPERATORS = ['=', '+=', '-=', '*=', '/=', '%=', '&=', '|=', '^=', '<<=', '>>='];

/**
 * @param {RuleOrLiteral} rule
 * @returns {SeqRule}
 */
function commaSep1(rule) {
  return seq(rule, repeat(seq(',', rule)));
}

/**
 * A comma-separated list that may be empty and may end with a trailing comma.
 * @param {RuleOrLiteral} rule
 */
function commaList(rule) {
  return optional(seq(commaSep1(rule), optional(',')));
}

module.exports = grammar({
  name: 'glass',

  externals: $ => [
    $._newline, // a statement-ending newline (§4.1 rules a–c)
    $._signature_end, // end of a body-less `fn` header (outline syntax)
    $.string_content, // text inside "..."
    $._multiline_string_content, // text inside """..."""
    $._error_sentinel, // never produced; signals error recovery to the scanner
  ],

  extras: $ => [/\s/, $.comment, $.doc_comment],

  word: $ => $.identifier,

  supertypes: $ => [$._expression, $._type, $._pattern, $._literal],

  inline: $ => [$._semi, $._path, $._effects],

  conflicts: $ => [
    // A struct literal can't appear directly in an `if`/`while`/`for`/`match` head
    // or before a contract-terminated body, so `x {` is either a struct literal or
    // an expression followed by a block. GLR keeps both and drops the one that fails.
    [$._expression, $.struct_expression],
    // `uses io, x: T`: the comma may continue the effect list or the enclosing list.
    [$._type_uses_clause],
  ],

  rules: {
    source_file: $ => repeat(seq($._item, repeat($._semi))),

    _semi: $ => choice($._newline, ';'),

    // ------------------------------------------------------------------
    // Items
    // ------------------------------------------------------------------

    _item: $ => choice(
      $.use_declaration,
      $.const_item,
      $.function_item,
      $.function_signature,
      $.struct_item,
      $.enum_item,
      $.impl_item,
      $.test_item,
    ),

    visibility_modifier: _ => 'pub',

    // use std.json | use std.json.{decode, encode as enc}
    // (`as` is allowed only inside the braces, to resolve a name clash).
    use_declaration: $ => seq(
      'use',
      field('path', $._path),
      optional(seq('.', field('list', $.use_list))),
    ),

    use_list: $ => seq('{', commaList(choice($.identifier, $.use_as_clause)), '}'),

    use_as_clause: $ => seq(field('name', $.identifier), 'as', field('alias', $.identifier)),

    _path: $ => choice($.identifier, $.scoped_identifier),

    scoped_identifier: $ => seq(
      field('path', $._path),
      '.',
      field('name', $.identifier),
    ),

    // `const NAME: Type = value`; the value is absent in outline syntax.
    const_item: $ => seq(
      optional($.visibility_modifier),
      'const',
      field('name', $.identifier),
      ':',
      field('type', $._type),
      optional(seq('=', field('value', $._expression))),
    ),

    function_item: $ => seq(
      $._function_header,
      field('body', $.block),
    ),

    // A declaration without a body, as `glass outline` and docs/STDLIB.md print it.
    function_signature: $ => seq(
      $._function_header,
      choice($._signature_end, ';'),
    ),

    _function_header: $ => seq(
      optional($.visibility_modifier),
      'fn',
      field('name', $.identifier),
      optional(field('type_parameters', $.type_parameters)),
      field('parameters', $.parameters),
      optional(seq('->', field('return_type', $._return_type))),
      optional(field('effects', $.uses_clause)),
      repeat(choice($.requires_clause, $.ensures_clause)),
    ),

    type_parameters: $ => seq('[', commaSep1($.type_parameter), optional(','), ']'),

    type_parameter: $ => seq(
      field('name', alias($.identifier, $.type_identifier)),
      optional(seq(':', field('bounds', $.trait_bounds))),
    ),

    trait_bounds: $ => seq(
      alias($.identifier, $.type_identifier),
      repeat(seq('+', alias($.identifier, $.type_identifier))),
    ),

    parameters: $ => seq('(', commaList(choice($.self_parameter, $.parameter)), ')'),

    self_parameter: $ => seq(optional($.mutable_specifier), $.self),

    mutable_specifier: _ => 'var',

    parameter: $ => seq(
      field('name', $.identifier),
      ':',
      field('type', $._type),
      optional(seq('=', field('default', $._expression))),
    ),

    // `uses net, io` in an item header. Trailing commas are allowed in every list.
    uses_clause: $ => seq('uses', $._effects, optional(',')),

    // In a function *type* a trailing comma would be ambiguous with the list the type
    // sits in (`on_save: fn(String) -> () uses io,`), so it belongs to that list.
    _type_uses_clause: $ => seq('uses', $._effects),

    _effects: $ => commaSep1(alias($.identifier, $.effect)),

    // prec.left: after a trailing comma, `{` is the body, not a block expression.
    requires_clause: $ => prec.left(seq('requires', commaSep1($._expression), optional(','))),

    ensures_clause: $ => prec.left(seq('ensures', commaSep1($._expression), optional(','))),

    struct_item: $ => seq(
      optional($.visibility_modifier),
      'struct',
      field('name', alias($.identifier, $.type_identifier)),
      optional(field('type_parameters', $.type_parameters)),
      repeat($.requires_clause),
      field('body', $.field_declaration_list),
    ),

    field_declaration_list: $ => seq('{', commaList($.field_declaration), '}'),

    field_declaration: $ => seq(
      field('name', alias($.identifier, $.field_identifier)),
      ':',
      field('type', $._type),
      optional($.wire_name),
      optional(seq('=', field('default', $._expression))),
    ),

    // `as "createdAt"`: the name used by JSON, CSV and command-line flags.
    wire_name: $ => seq('as', field('name', $._string)),

    enum_item: $ => seq(
      optional($.visibility_modifier),
      'enum',
      field('name', alias($.identifier, $.type_identifier)),
      optional(field('type_parameters', $.type_parameters)),
      field('body', $.enum_variant_list),
    ),

    enum_variant_list: $ => seq('{', commaList($.enum_variant), '}'),

    enum_variant: $ => seq(
      field('name', $.identifier),
      optional(field('fields', $.variant_fields)),
      optional($.wire_name),
    ),

    variant_fields: $ => seq('(', commaList($.field_declaration), ')'),

    impl_item: $ => seq(
      'impl',
      field('type', $._type),
      field('body', $.impl_body),
    ),

    impl_body: $ => seq(
      '{',
      repeat(choice($.function_item, $.function_signature, $.const_item)),
      '}',
    ),

    // test "name" [for x: T [in a..b], ...] [requires cond] { ... }
    test_item: $ => seq(
      'test',
      field('name', $._string),
      optional(seq('for', field('inputs', $.test_inputs))),
      repeat($.requires_clause),
      field('body', $.block),
    ),

    test_inputs: $ => commaSep1($.test_input),

    test_input: $ => seq(
      field('name', $.identifier),
      ':',
      field('type', $._type),
      optional(seq('in', field('range', $._expression))),
    ),

    // ------------------------------------------------------------------
    // Types
    // ------------------------------------------------------------------

    _type: $ => choice($._type_except_function, $.function_type),

    // In a return type, a function type can't carry `uses` unless parenthesized:
    // `-> fn(A) -> B uses io` gives the *declared* function the `io` effect.
    _return_type: $ => choice(
      $._type_except_function,
      alias($._bare_function_type, $.function_type),
    ),

    _type_except_function: $ => choice(
      alias($.identifier, $.type_identifier),
      $.scoped_type_identifier,
      $.generic_type,
      $.tuple_type,
      $.unit_type,
      $.parenthesized_type,
    ),

    scoped_type_identifier: $ => seq(
      field('path', $._path),
      '.',
      field('name', alias($.identifier, $.type_identifier)),
    ),

    generic_type: $ => seq(
      field('type', choice(alias($.identifier, $.type_identifier), $.scoped_type_identifier)),
      field('type_arguments', $.type_arguments),
    ),

    type_arguments: $ => seq('[', commaSep1($._type), optional(','), ']'),

    tuple_type: $ => seq('(', $._type, ',', commaList($._type), ')'),

    unit_type: _ => seq('(', ')'),

    parenthesized_type: $ => seq('(', $._type, ')'),

    function_type: $ => seq(
      'fn',
      field('parameters', $.function_type_parameters),
      '->',
      field('return_type', $._return_type),
      optional(field('effects', alias($._type_uses_clause, $.uses_clause))),
    ),

    _bare_function_type: $ => seq(
      'fn',
      field('parameters', $.function_type_parameters),
      '->',
      field('return_type', $._return_type),
    ),

    function_type_parameters: $ => seq('(', commaList($._type), ')'),

    // ------------------------------------------------------------------
    // Statements
    // ------------------------------------------------------------------

    block: $ => seq(
      '{',
      repeat(seq($._statement, repeat1($._semi))),
      optional($._statement),
      '}',
    ),

    _statement: $ => choice(
      $.let_declaration,
      $.assignment_statement,
      $.for_statement,
      $.while_statement,
      $.expression_statement,
    ),

    // `let` binds immutably, `var` mutably.
    let_declaration: $ => seq(
      choice('let', alias('var', $.mutable_specifier)),
      field('pattern', $._binding_pattern),
      optional(seq(':', field('type', $._type))),
      '=',
      field('value', $._expression),
    ),

    _binding_pattern: $ => choice($.identifier, $.wildcard_pattern, $.tuple_pattern),

    assignment_statement: $ => seq(
      field('left', $._expression),
      field('operator', choice(...ASSIGNMENT_OPERATORS)),
      field('right', $._expression),
    ),

    for_statement: $ => seq(
      'for',
      field('pattern', $._binding_pattern),
      'in',
      field('value', $._expression),
      field('body', $.block),
    ),

    while_statement: $ => seq(
      'while',
      field('condition', $._expression),
      field('body', $.block),
    ),

    expression_statement: $ => $._expression,

    // ------------------------------------------------------------------
    // Expressions
    // ------------------------------------------------------------------

    _expression: $ => choice(
      $.identifier,
      $.self,
      $._literal,
      $.unary_expression,
      $.binary_expression,
      $.range_expression,
      $.try_expression,
      $.call_expression,
      $.field_expression,
      $.index_expression,
      $.lambda_expression,
      $._expression_ending_with_block,
      $.spawn_expression,
      $.return_expression,
      $.break_expression,
      $.continue_expression,
      $.struct_expression,
      $.list_expression,
      $.map_expression,
      $.tuple_expression,
      $.unit_expression,
      $.parenthesized_expression,
    ),

    unary_expression: $ => prec(PREC.unary, seq(
      field('operator', choice('-', '!')),
      field('operand', $._expression),
    )),

    binary_expression: $ => {
      const table = [
        [PREC.or, '||'],
        [PREC.and, '&&'],
        [PREC.compare, choice('==', '!=', '<', '<=', '>', '>=')],
        [PREC.bitor, '|'],
        [PREC.bitxor, '^'],
        [PREC.bitand, '&'],
        [PREC.shift, choice('<<', '>>')],
        [PREC.additive, choice('+', '-')],
        [PREC.multiplicative, choice('*', '/', '%')],
      ];
      return choice(...table.map(([precedence, operator]) => prec.left(
        /** @type {number} */ (precedence),
        seq(
          field('left', $._expression),
          // @ts-ignore
          field('operator', operator),
          field('right', $._expression),
        ),
      )));
    },

    range_expression: $ => prec.left(PREC.range, seq(
      field('start', $._expression),
      field('operator', choice('..', '..=')),
      field('end', $._expression),
    )),

    try_expression: $ => prec(PREC.postfix, seq($._expression, '?')),

    call_expression: $ => prec(PREC.postfix, seq(
      field('function', $._expression),
      field('arguments', $.arguments),
    )),

    arguments: $ => seq('(', commaList(choice($._expression, $.named_argument)), ')'),

    named_argument: $ => seq(
      field('name', $.identifier),
      ':',
      field('value', $._expression),
    ),

    field_expression: $ => prec(PREC.postfix, seq(
      field('value', $._expression),
      '.',
      field('field', choice(
        alias($.identifier, $.field_identifier),
        alias($._tuple_index, $.integer_literal),
      )),
    )),

    _tuple_index: _ => /[0-9]+/,

    index_expression: $ => prec(PREC.postfix, seq(
      field('value', $._expression),
      '[',
      field('index', $._expression),
      ']',
    )),

    // fn(x) => expr, fn(x: Int) => { ... }
    lambda_expression: $ => prec.right(PREC.lambda, seq(
      'fn',
      field('parameters', $.lambda_parameters),
      '=>',
      field('body', $._expression),
    )),

    lambda_parameters: $ => seq('(', commaList($.lambda_parameter), ')'),

    lambda_parameter: $ => seq(
      field('name', $.identifier),
      optional(seq(':', field('type', $._type))),
    ),

    if_expression: $ => prec.right(seq(
      'if',
      field('condition', $._expression),
      field('consequence', $.block),
      optional(field('alternative', $.else_clause)),
    )),

    else_clause: $ => seq('else', choice($.block, $.if_expression)),

    match_expression: $ => seq(
      'match',
      field('value', $._expression),
      field('body', $.match_block),
    ),

    // Arms are comma-separated; the comma is optional after a block body.
    match_block: $ => seq(
      '{',
      optional(seq(
        repeat($.match_arm),
        alias($.last_match_arm, $.match_arm),
      )),
      '}',
    ),

    match_arm: $ => prec.right(seq(
      field('pattern', $.match_pattern),
      '=>',
      choice(
        seq(field('value', $._arm_value), ','),
        field('value', prec(1, $._expression_ending_with_block)),
      ),
    )),

    last_match_arm: $ => seq(
      field('pattern', $.match_pattern),
      '=>',
      field('value', $._arm_value),
      optional(','),
    ),

    // An arm's body may be an assignment (`"-v" => verbose = true`), whose
    // value is `()`. It needs a comma like any body that isn't a block.
    _arm_value: $ => choice($._expression, $.assignment_statement),

    match_pattern: $ => seq(
      $._pattern,
      optional(seq('if', field('guard', $._expression))),
    ),

    _expression_ending_with_block: $ => choice(
      $.block,
      $.if_expression,
      $.match_expression,
      $.scope_expression,
    ),

    scope_expression: $ => seq('scope', field('body', $.block)),

    spawn_expression: $ => prec.right(PREC.jump, seq('spawn', field('value', $._expression))),

    return_expression: $ => prec.right(PREC.jump, seq('return', optional(field('value', $._expression)))),

    break_expression: _ => 'break',

    continue_expression: _ => 'continue',

    // Point { x: 1.0, y }, http.Response { status: 200, body: "ok" }
    struct_expression: $ => seq(
      field('name', choice($.identifier, $.field_expression)),
      field('body', $.field_initializer_list),
    ),

    field_initializer_list: $ => seq(
      '{',
      commaList(choice($.field_initializer, $.shorthand_field_initializer)),
      '}',
    ),

    field_initializer: $ => seq(
      field('field', alias($.identifier, $.field_identifier)),
      ':',
      field('value', $._expression),
    ),

    shorthand_field_initializer: $ => $.identifier,

    list_expression: $ => seq('[', commaList($._expression), ']'),

    // ["a": 1, "b": 2] and the empty map [:]
    map_expression: $ => seq(
      '[',
      choice(':', seq(commaSep1($.map_entry), optional(','))),
      ']',
    ),

    map_entry: $ => seq(field('key', $._expression), ':', field('value', $._expression)),

    tuple_expression: $ => seq('(', $._expression, ',', commaList($._expression), ')'),

    unit_expression: _ => seq('(', ')'),

    parenthesized_expression: $ => seq('(', $._expression, ')'),

    self: _ => 'self',

    // ------------------------------------------------------------------
    // Patterns
    // ------------------------------------------------------------------

    _pattern: $ => choice(
      $._literal_pattern,
      $.identifier,
      $.scoped_identifier,
      $.wildcard_pattern,
      $.tuple_pattern,
      $.variant_pattern,
      $.or_pattern,
    ),

    _literal_pattern: $ => choice(
      $.integer_literal,
      $.float_literal,
      $.negative_literal,
      $.boolean_literal,
      $.char_literal,
      $._string,
    ),

    negative_literal: $ => seq('-', choice($.integer_literal, $.float_literal)),

    wildcard_pattern: _ => '_',

    tuple_pattern: $ => seq('(', commaList($._pattern), ')'),

    // Some(x), Shape.Circle(radius), Shape.Rect(width: w, ..), Err(http.HttpError.Timeout)
    variant_pattern: $ => seq(
      field('type', $._path),
      '(',
      commaList(choice($._pattern, $.field_pattern, $.remaining_field_pattern)),
      ')',
    ),

    field_pattern: $ => seq(
      field('name', alias($.identifier, $.field_identifier)),
      ':',
      field('pattern', $._pattern),
    ),

    remaining_field_pattern: _ => '..',

    or_pattern: $ => prec.left(seq($._pattern, '|', $._pattern)),

    // ------------------------------------------------------------------
    // Literals
    // ------------------------------------------------------------------

    _literal: $ => choice(
      $.integer_literal,
      $.float_literal,
      $.boolean_literal,
      $.char_literal,
      $.string_literal,
      $.multiline_string_literal,
      $.raw_string_literal,
    ),

    _string: $ => choice($.string_literal, $.multiline_string_literal, $.raw_string_literal),

    integer_literal: _ => token(choice(
      /0[xX][0-9a-fA-F_]*[0-9a-fA-F][0-9a-fA-F_]*/,
      /0[oO][0-7_]*[0-7][0-7_]*/,
      /0[bB][01_]*[01][01_]*/,
      /[0-9][0-9_]*/,
    )),

    // Digits on both sides of the point keep `1.max(2)` and `0..10` unambiguous.
    float_literal: _ => token(choice(
      /[0-9][0-9_]*\.[0-9][0-9_]*([eE][+-]?[0-9][0-9_]*)?/,
      /[0-9][0-9_]*[eE][+-]?[0-9][0-9_]*/,
    )),

    boolean_literal: _ => choice('true', 'false'),

    char_literal: _ => token(seq(
      '\'',
      choice(
        /[^'\\\n]/,
        /\\u\{[0-9a-fA-F]{1,6}\}/,
        /\\[ntr0\\"'${]/,
      ),
      '\'',
    )),

    string_literal: $ => seq(
      '"',
      repeat(choice($.string_content, $.escape_sequence, $.interpolation)),
      token.immediate('"'),
    ),

    // Content starts on the line after the opening """; common indentation is stripped.
    multiline_string_literal: $ => seq(
      '"""',
      repeat(choice(
        alias($._multiline_string_content, $.string_content),
        $.escape_sequence,
        $.interpolation,
      )),
      token.immediate('"""'),
    ),

    raw_string_literal: _ => token(seq('r"', /[^"\n]*/, '"')),

    // The escapes glass accepts; any other `\x` is an error (E0003).
    escape_sequence: _ => token.immediate(seq(
      '\\',
      choice(
        /u\{[0-9a-fA-F]{1,6}\}/,
        /[ntr0\\"'${]/,
      ),
    )),

    interpolation: $ => seq(
      token.immediate('${'),
      field('value', $._expression),
      '}',
    ),

    // ------------------------------------------------------------------
    // Lexical
    // ------------------------------------------------------------------

    identifier: _ => /[A-Za-z_][A-Za-z0-9_]*/,

    // `///` documents the next item; `//` is an ordinary comment. No block comments.
    doc_comment: _ => token(prec(2, seq('///', /[^\n]*/))),

    comment: _ => token(prec(1, seq('//', /[^\n]*/))),
  },
});
