; (Studio addition.) tree-sitter-graphql 0.1.0 ships no highlights, so
; these are written here, after its node types. The first pattern to
; match a node colors it.

(comment) @comment
(description) @comment.doc

(string_value) @string
(int_value) @number
(float_value) @number
(boolean_value) @boolean
(null_value) @constant.builtin
(enum_value) @constant

(variable) @variable.parameter
(directive "@" @attribute (name) @attribute)

(fragment_name) @function
(operation_definition (name) @function)
(field (alias (name) @property))
(field (name) @property)
(field_definition (name) @property)
(input_value_definition (name) @variable.parameter)
(argument (name) @variable.parameter)
(object_field (name) @property)
(enum_value_definition (enum_value) @constant)

(named_type (name) @type)
(type_condition (named_type (name) @type))
(object_type_definition (name) @type)
(interface_type_definition (name) @type)
(union_type_definition (name) @type)
(enum_type_definition (name) @type)
(input_object_type_definition (name) @type)
(scalar_type_definition (name) @type)
(directive_definition (name) @attribute)
(directive_location) @constant

[
  "query"
  "mutation"
  "subscription"
  "fragment"
  "on"
  "type"
  "interface"
  "union"
  "enum"
  "input"
  "scalar"
  "schema"
  "extend"
  "implements"
  "directive"
  "repeatable"
] @keyword

[
  "{"
  "}"
  "("
  ")"
  "["
  "]"
] @punctuation.bracket

[
  ":"
  "="
  "|"
  "&"
  "!"
  "..."
] @punctuation.delimiter
