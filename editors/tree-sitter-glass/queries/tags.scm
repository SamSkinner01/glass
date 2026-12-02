; Symbols for code navigation (`tree-sitter tags`, GitHub-style tagging).

(source_file
  (doc_comment)* @doc
  .
  (function_item
    name: (identifier) @name) @definition.function
  (#strip! @doc "^///\\s?")
  (#select-adjacent! @doc @definition.function))

(source_file
  (doc_comment)* @doc
  .
  (function_signature
    name: (identifier) @name) @definition.function
  (#strip! @doc "^///\\s?")
  (#select-adjacent! @doc @definition.function))

(impl_body
  (doc_comment)* @doc
  .
  (function_item
    name: (identifier) @name) @definition.method
  (#strip! @doc "^///\\s?")
  (#select-adjacent! @doc @definition.method))

(impl_body
  (doc_comment)* @doc
  .
  (function_signature
    name: (identifier) @name) @definition.method
  (#strip! @doc "^///\\s?")
  (#select-adjacent! @doc @definition.method))

(
  (doc_comment)* @doc
  .
  (struct_item
    name: (type_identifier) @name) @definition.class
  (#strip! @doc "^///\\s?")
  (#select-adjacent! @doc @definition.class))

(
  (doc_comment)* @doc
  .
  (enum_item
    name: (type_identifier) @name) @definition.class
  (#strip! @doc "^///\\s?")
  (#select-adjacent! @doc @definition.class))

(
  (doc_comment)* @doc
  .
  (const_item
    name: (identifier) @name) @definition.constant
  (#strip! @doc "^///\\s?")
  (#select-adjacent! @doc @definition.constant))

(enum_variant
  name: (identifier) @name) @definition.constant

(test_item
  name: (_) @name) @definition.test

(impl_item
  type: [
    (type_identifier) @name
    (generic_type
      type: (type_identifier) @name)
  ]) @reference.implementation

(call_expression
  function: (identifier) @name) @reference.call

(call_expression
  function: (field_expression
    field: (field_identifier) @name)) @reference.call

(struct_expression
  name: [
    (identifier) @name
    (field_expression
      field: (field_identifier) @name)
  ]) @reference.class
