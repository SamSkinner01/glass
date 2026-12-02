; Scopes, definitions and references (nvim-treesitter conventions).

; Scopes
[
  (source_file)
  (function_item)
  (impl_item)
  (test_item)
  (block)
  (lambda_expression)
  (for_statement)
  (match_arm)
] @local.scope

; Items
(function_item
  name: (identifier) @local.definition.function)

(function_signature
  name: (identifier) @local.definition.function)

(const_item
  name: (identifier) @local.definition.constant)

(struct_item
  name: (type_identifier) @local.definition.type)

(enum_item
  name: (type_identifier) @local.definition.type)

(type_parameter
  name: (type_identifier) @local.definition.type)

(enum_variant
  name: (identifier) @local.definition.enum)

(field_declaration
  name: (field_identifier) @local.definition.field)

; Imports
(use_declaration
  path: (identifier) @local.definition.import)

(use_declaration
  path: (scoped_identifier
    name: (identifier) @local.definition.import)
  !list)

(use_list
  (identifier) @local.definition.import)

(use_as_clause
  alias: (identifier) @local.definition.import)

; Parameters
(parameter
  name: (identifier) @local.definition.parameter)

(self_parameter
  (self) @local.definition.parameter)

(lambda_parameter
  name: (identifier) @local.definition.parameter)

(test_input
  name: (identifier) @local.definition.parameter)

; Bindings
(let_declaration
  pattern: (identifier) @local.definition.var)

(for_statement
  pattern: (identifier) @local.definition.var)

(tuple_pattern
  (identifier) @local.definition.var)

(field_pattern
  pattern: (identifier) @local.definition.var)

; `Shape.Circle(radius)` binds `radius`; `Some(x)` binds `x`.
((variant_pattern
  (identifier) @local.definition.var)
  (#match? @local.definition.var "^[a-z_]"))

((match_pattern
  (identifier) @local.definition.var)
  (#match? @local.definition.var "^[a-z_]"))

; References
(identifier) @local.reference

(type_identifier) @local.reference
