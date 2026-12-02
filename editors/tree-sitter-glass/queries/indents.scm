; Indentation (nvim-treesitter conventions).

[
  (block)
  (field_declaration_list)
  (enum_variant_list)
  (variant_fields)
  (impl_body)
  (match_block)
  (field_initializer_list)
  (use_list)
  (arguments)
  (parameters)
  (lambda_parameters)
  (type_parameters)
  (type_arguments)
  (function_type_parameters)
  (list_expression)
  (map_expression)
  (tuple_expression)
  (parenthesized_expression)
  (tuple_pattern)
  (variant_pattern)
] @indent.begin

; Contract clauses on their own lines are indented under the header.
[
  (requires_clause)
  (ensures_clause)
] @indent.begin

[
  "}"
  ")"
  "]"
] @indent.branch @indent.end

; `} else {` and a lone `else` line stay at the `if`'s level.
(else_clause
  "else" @indent.branch)

[
  (comment)
  (doc_comment)
] @indent.auto

[
  (string_literal)
  (multiline_string_literal)
] @indent.ignore
