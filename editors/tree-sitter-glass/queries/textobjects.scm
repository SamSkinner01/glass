; Text objects (nvim-treesitter-textobjects conventions).

(function_item
  body: (block
    .
    "{"
    _+ @function.inner
    "}")) @function.outer

(function_signature) @function.outer

(lambda_expression
  body: (_) @function.inner) @function.outer

(struct_item
  body: (field_declaration_list
    .
    "{"
    _+ @class.inner
    "}")) @class.outer

(enum_item
  body: (enum_variant_list
    .
    "{"
    _+ @class.inner
    "}")) @class.outer

(impl_item
  body: (impl_body
    .
    "{"
    _+ @class.inner
    "}")) @class.outer

(test_item
  body: (block
    .
    "{"
    _+ @test.inner
    "}")) @test.outer

; Parameters and arguments, with their separating comma for the outer object.
(parameters
  "," @parameter.outer
  .
  [
    (parameter)
    (self_parameter)
  ] @parameter.inner @parameter.outer)

(parameters
  .
  [
    (parameter)
    (self_parameter)
  ] @parameter.inner @parameter.outer
  .
  ","? @parameter.outer)

(arguments
  "," @parameter.outer
  .
  (_) @parameter.inner @parameter.outer)

(arguments
  .
  (_) @parameter.inner @parameter.outer
  .
  ","? @parameter.outer)

(lambda_parameters
  (lambda_parameter) @parameter.inner @parameter.outer)

(call_expression
  arguments: (arguments
    .
    "("
    _+ @call.inner
    ")")) @call.outer

(call_expression) @call.outer

(if_expression
  consequence: (block
    .
    "{"
    _+ @conditional.inner
    "}")) @conditional.outer

(match_expression
  body: (match_block
    .
    "{"
    _+ @conditional.inner
    "}")) @conditional.outer

(for_statement
  body: (block
    .
    "{"
    _+ @loop.inner
    "}")) @loop.outer

(while_statement
  body: (block
    .
    "{"
    _+ @loop.inner
    "}")) @loop.outer

(block
  .
  "{"
  _+ @block.inner
  "}") @block.outer

(scope_expression) @block.outer

[
  (comment)
  (doc_comment)
] @comment.outer

(return_expression
  (_)? @return.inner) @return.outer

(let_declaration
  pattern: (_) @assignment.lhs
  value: (_) @assignment.rhs) @assignment.outer

(assignment_statement
  left: (_) @assignment.lhs
  right: (_) @assignment.rhs) @assignment.outer

(match_arm) @statement.outer
