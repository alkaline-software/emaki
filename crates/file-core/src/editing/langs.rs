//! Every language's editing, as Helix's release names it in the studio's grammars: one step of indent, the marks of a comment, the pairs an open closes, the formatter Helix names, and the query that says where a new line starts. Written by the studio's standards (`scripts/grammar-packs.R --editing`): run that again, edit nothing here. The queries are Helix's, under the Mozilla Public License 2.0.

use super::Lang;

pub const HELIX: &str = "25.07.1";

pub const LANGS: &[Lang] = &[
    Lang { key: "rust", unit: Some("    "), tab_width: 4, comments: &["//", "///", "//!"], blocks: &[("/*", "*/"), ("/**", "*/"), ("/*!", "*/")], pairs: &[('"', '"'), ('(', ')'), ('[', ']'), ('`', '`'), ('{', '}')], formatter: None, indents: r#"[
  (use_list)
  (block)
  (match_block)
  (arguments)
  (parameters)
  (declaration_list)
  (field_declaration_list)
  (field_initializer_list)
  (struct_pattern)
  (tuple_pattern)
  (unit_expression)
  (enum_variant_list)
  (call_expression)
  (binary_expression)
  (field_expression)
  (await_expression)
  (tuple_expression)
  (array_expression)
  (where_clause)
  (type_cast_expression)

  (token_tree)
  (macro_definition)
  (token_tree_pattern)
  (token_repetition)
] @indent

[
  "}"
  "]"
  ")"
] @outdent

; Indent the right side of assignments.
; The #not-same-line? predicate is required to prevent an extra indent for e.g.
; an else-clause where the previous if-clause starts on the same line as the assignment.
(assignment_expression
  .
  (_) @expr-start
  right: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(compound_assignment_expr
  .
  (_) @expr-start
  right: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(let_declaration
  "let" @expr-start
  value: (_) @indent
  alternative: (_)? @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(let_condition
  .
  (_) @expr-start
  value: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(if_expression
  .
  (_) @expr-start
  condition: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(static_item
  .
  (_) @expr-start
  value: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(field_pattern
  .
  (_) @expr-start
  pattern: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
; Indent type aliases that span multiple lines, similar to
; regular assignment expressions
(type_item
  .
  (_) @expr-start
  type: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)

; Some field expressions where the left part is a multiline expression are not
; indented by cargo fmt.
; Because this multiline expression might be nested in an arbitrary number of
; field expressions, this can only be matched using a Regex.
(field_expression
  value: (_) @val
  "." @outdent
  ; Check whether the first line ends with `(`, `{` or `[` (up to whitespace).
  (#match? @val "(\\A[^\\n\\r]+(\\(|\\{|\\[)[\\t ]*(\\n|\\r))")
)
; Same as above, but with an additional `call_expression`. This is required since otherwise
; the arguments of the function call won't be outdented.
(call_expression
  function: (field_expression
    value: (_) @val
    "." @outdent
    (#match? @val "(\\A[^\\n\\r]+(\\(|\\{|\\[)[\\t ]*(\\n|\\r))")
  )
  arguments: (_) @outdent
)


; Indent if guards in patterns.
; Since the tree-sitter grammar doesn't create a node for the if expression,
; it's not possible to do this correctly in all cases. Indenting the tail of the
; whole pattern whenever it contains an `if` only fails if the `if` appears after
; the second line of the pattern (which should only rarely be the case)
(match_pattern
  .
  (_) @expr-start
  "if" @pattern-guard
  (#not-same-line? @expr-start @pattern-guard)
) @indent

; Align closure parameters if they span more than one line
(closure_parameters
  "|"
  .
  (_) @anchor
  (_) @expr-end
  .
  (#not-same-line? @anchor @expr-end)
) @align

(for_expression
  "in" @in
  .
  (_) @indent
  (#not-same-line? @in @indent)
  (#set! "scope" "all")
)
  "# },
    Lang { key: "sway", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (use_list)
  (block)
  (match_block)
  (arguments)
  (parameters)
  (declaration_list)
  (field_declaration_list)
  (field_initializer_list)
  (struct_pattern)
  (tuple_pattern)
  (unit_expression)
  (enum_variant_list)
  (call_expression)
  (binary_expression)
  (field_expression)
  (tuple_expression)
  (array_expression)
  (where_clause)

  (token_tree)
] @indent

[
  "}"
  "]"
  ")"
] @outdent

; Indent the right side of assignments.
; The #not-same-line? predicate is required to prevent an extra indent for e.g.
; an else-clause where the previous if-clause starts on the same line as the assignment.
(assignment_expression
  .
  (_) @expr-start
  right: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(compound_assignment_expr
  .
  (_) @expr-start
  right: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(let_declaration
  .
  (_) @expr-start
  value: (_) @indent
  alternative: (_)? @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(if_expression
  .
  (_) @expr-start
  condition: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)

; Some field expressions where the left part is a multiline expression are not
; indented by cargo fmt.
; Because this multiline expression might be nested in an arbitrary number of
; field expressions, this can only be matched using a Regex.
(field_expression
  value: (_) @val
  "." @outdent
  (#match? @val "(\\A[^\\n\\r]+\\([\\t ]*(\\n|\\r).*)|(\\A[^\\n\\r]*\\{[\\t ]*(\\n|\\r))")
)"# },
    Lang { key: "toml", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "awk", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "protobuf", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (message_body)
  (enum_body)
  (oneof_body)
  (service_body)
  (rpc_body)
  (block_lit)
] @indent

"}" @outdent
"# },
    Lang { key: "textproto", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("txtpbfmt", &[])), indents: r#"[
  (message_value)
  (message_list)
  (scalar_list)
] @indent

[
  (close_arrow)
  (close_square)
  (close_squiggly)
] @outdent"# },
    Lang { key: "elixir", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (after_block)
  (anonymous_function)
  (catch_block)
  (do_block)
  (else_block)
  (rescue_block)
  (stab_clause)
] @indent

[
  "end"
] @outdent"# },
    Lang { key: "fennel", unit: Some("  "), tab_width: 2, comments: &[";"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("fnlfmt", &["-"])), indents: "" },
    Lang { key: "fish", unit: Some("    "), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("fish_indent", &[])), indents: r#"[
  (function_definition)
  (while_statement)
  (for_statement)
  (if_statement)
  (begin_statement)
  (switch_statement)
] @indent

[
  "end"
] @outdent"# },
    Lang { key: "mojo", unit: Some("    "), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("pixi", &["run", "mojo", "format", "-q", "-"])), indents: r#"[
  (list)
  (tuple)
  (dictionary)
  (set)

  (if_statement)
  (for_statement)
  (while_statement)
  (with_statement)
  (try_statement)
  (match_statement)
  (case_clause)
  (import_from_statement)

  (parenthesized_expression)
  (generator_expression)
  (list_comprehension)
  (set_comprehension)
  (dictionary_comprehension)

  (tuple_pattern)
  (list_pattern)
  (argument_list)
  (parameters)
  (binary_operator)

  (function_definition)
  (class_definition)
] @indent

; Workaround for the tree-sitter grammar creating large errors when a
; try_statement is missing the except/finally clause
(ERROR
  "try"
  .
  ":" @indent @extend)
(ERROR
  .
  "def") @indent @extend
(ERROR
  (block) @indent @extend
  (#set! "scope" "all"))

[
  (if_statement)
  (for_statement)
  (while_statement)
  (with_statement)
  (try_statement)
  (match_statement)
  (case_clause)

  (function_definition)
  (class_definition)
] @extend

[
  (return_statement)
  (break_statement)
  (continue_statement)
  (raise_statement)
  (pass_statement)
] @extend.prevent-once

[
  ")"
  "]"
  "}"
] @outdent
(elif_clause
  "elif" @outdent)
(else_clause
  "else" @outdent)

(parameters
  .
  (identifier) @anchor
  (#set! "scope" "tail")) @align
(argument_list
  .
  (_) @anchor
  (#set! "scope" "tail")) @align


"# },
    Lang { key: "json", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (object)
  (array)
] @indent

[
  "]"
  "}"
] @outdent"# },
    Lang { key: "jsonc", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (object)
  (array)
] @indent

[
  "]"
  "}"
] @outdent

"# },
    Lang { key: "json-ld", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (object)
  (array)
] @indent

[
  "]"
  "}"
] @outdent

"# },
    Lang { key: "json5", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "c", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (compound_statement)
  (declaration_list)
  (field_declaration_list)
  (enumerator_list)
  (parameter_list)
  (init_declarator)
  (expression_statement)
] @indent

[
  "case"
  "}"
  "]"
  ")"
] @outdent

(if_statement
  consequence: (_) @indent
  (#not-kind-eq? @indent "compound_statement")
  (#set! "scope" "all"))
(while_statement
  body: (_) @indent
  (#not-kind-eq? @indent "compound_statement")
  (#set! "scope" "all"))
(do_statement
  body: (_) @indent
  (#not-kind-eq? @indent "compound_statement")
  (#set! "scope" "all"))
(for_statement
  ")"
  (_) @indent
  (#not-kind-eq? @indent "compound_statement")
  (#set! "scope" "all"))

(parameter_list
  . (parameter_declaration) @anchor
  (#set! "scope" "tail")) @align
(argument_list
  . (_) @anchor
  (#set! "scope" "tail")) @align
; These are a bit opinionated since some people just indent binary/ternary expressions spanning multiple lines.
; Since they are only triggered when a newline is inserted into an already complete binary/ternary expression,
; this should happen rarely, so it is not a big deal either way.
; Additionally, adding these queries has the advantage of preventing such continuation lines from being used
; as the baseline when the `hybrid` indent heuristic is used (which is desirable since their indentation is so inconsistent). 
(binary_expression
  (#set! "scope" "tail")) @anchor @align
(conditional_expression
  "?" @anchor
  (#set! "scope" "tail")) @align"# },
    Lang { key: "cpp", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (compound_statement)
  (declaration_list)
  (field_declaration_list)
  (enumerator_list)
  (parameter_list)
  (init_declarator)
  (expression_statement)
] @indent

[
  "case"
  "}"
  "]"
  ")"
] @outdent

(if_statement
  consequence: (_) @indent
  (#not-kind-eq? @indent "compound_statement")
  (#set! "scope" "all"))
(while_statement
  body: (_) @indent
  (#not-kind-eq? @indent "compound_statement")
  (#set! "scope" "all"))
(do_statement
  body: (_) @indent
  (#not-kind-eq? @indent "compound_statement")
  (#set! "scope" "all"))
(for_statement
  ")"
  (_) @indent
  (#not-kind-eq? @indent "compound_statement")
  (#set! "scope" "all"))

(parameter_list
  . (parameter_declaration) @anchor
  (#set! "scope" "tail")) @align
(argument_list
  . (_) @anchor
  (#set! "scope" "tail")) @align
; These are a bit opinionated since some people just indent binary/ternary expressions spanning multiple lines.
; Since they are only triggered when a newline is inserted into an already complete binary/ternary expression,
; this should happen rarely, so it is not a big deal either way.
; Additionally, adding these queries has the advantage of preventing such continuation lines from being used
; as the baseline when the `hybrid` indent heuristic is used (which is desirable since their indentation is so inconsistent). 
(binary_expression
  (#set! "scope" "tail")) @anchor @align
(conditional_expression
  "?" @anchor
  (#set! "scope" "tail")) @align


(access_specifier) @outdent"# },
    Lang { key: "crystal", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("crystal", &["tool", "format", "-"])), indents: r#"[
  (param_list)
  (array)
  (block)
  (call)
  (class_def)
  (struct_def)
  (module_def)
  (enum_def)
  (lib_def)
  (fun_def)
  (method_def)
  (case)
  (select)
  (elsif)
  (if)
  (unless)
  (hash)
  (tuple)
] @indent

[
  ")"
  "}"
  "]"
  "end"
  "when"
  "in"
] @outdent"# },
    Lang { key: "c-sharp", unit: Some("\t"), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "cel", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "spicedb", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "go", unit: Some("\t"), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (import_declaration)
  (const_declaration)
  (type_declaration)
  (type_spec)
  (func_literal)
  (literal_value)
  (literal_element)
  (keyed_element)
  (expression_case)
  (default_case)
  (type_case)
  (communication_case)
  (argument_list)
  (field_declaration_list)
  (block)
  (var_declaration)
] @indent

[
  "]"
  ")"
] @outdent

; Switches and selects aren't indented, only their case bodies are.
; Outdent all closing braces except those closing switches or selects.
(
    (_ "}" @outdent) @outer
    (#not-kind-eq? @outer "select_statement")
    (#not-kind-eq? @outer "type_switch_statement")
    (#not-kind-eq? @outer "expression_switch_statement")
)

; Starting a line after a new case should indent.
[
  (communication_case)
  (expression_case)
  (default_case)
  (type_case)
] @extend"# },
    Lang { key: "gomod", unit: Some("\t"), tab_width: 4, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "gowork", unit: Some("\t"), tab_width: 4, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "javascript", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"

[
  (array)
  (object)
  (arguments)
  (formal_parameters)

  (statement_block)
  (switch_statement)
  (object_pattern)
  (class_body)
  (named_imports)

  (binary_expression)
  (return_statement)
  (template_substitution)
  (export_clause)
] @indent

[
  (switch_case)
  (switch_default)
] @indent @extend

[
  "}"
  "]"
  ")"
] @outdent

; See runtime/queries/ecma/README.md for more info.
"# },
    Lang { key: "jsx", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (jsx_element)
  (jsx_self_closing_element)
] @indent

(parenthesized_expression) @indent



[
  (array)
  (object)
  (arguments)
  (formal_parameters)

  (statement_block)
  (switch_statement)
  (object_pattern)
  (class_body)
  (named_imports)

  (binary_expression)
  (return_statement)
  (template_substitution)
  (export_clause)
] @indent

[
  (switch_case)
  (switch_default)
] @indent @extend

[
  "}"
  "]"
  ")"
] @outdent

; See runtime/queries/ecma/README.md for more info.
"# },
    Lang { key: "typescript", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (enum_declaration) 
  (interface_declaration)
  (object_type)
] @indent

[
  (array)
  (object)
  (arguments)
  (formal_parameters)

  (statement_block)
  (switch_statement)
  (object_pattern)
  (class_body)
  (named_imports)

  (binary_expression)
  (return_statement)
  (template_substitution)
  (export_clause)
] @indent

[
  (switch_case)
  (switch_default)
] @indent @extend

[
  "}"
  "]"
  ")"
] @outdent

; See runtime/queries/ecma/README.md for more info.
"# },
    Lang { key: "typespec", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (model_expression)
  (tuple_expression)
  (namespace_body)
  (interface_body)
  (union_body)
  (enum_body)
  (template_arguments)
  (template_parameters)
  (operation_arguments)
] @indent.begin

[
  "}"
  ")"
  ">"
  "]"
] @indent.end"# },
    Lang { key: "tsx", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (jsx_element)
  (jsx_self_closing_element)
] @indent

(parenthesized_expression) @indent

[
  (enum_declaration) 
  (interface_declaration)
  (object_type)
] @indent

[
  (array)
  (object)
  (arguments)
  (formal_parameters)

  (statement_block)
  (switch_statement)
  (object_pattern)
  (class_body)
  (named_imports)

  (binary_expression)
  (return_statement)
  (template_substitution)
  (export_clause)
] @indent

[
  (switch_case)
  (switch_default)
] @indent @extend

[
  "}"
  "]"
  ")"
] @outdent

; See runtime/queries/ecma/README.md for more info.
"# },
    Lang { key: "css", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (block)
] @indent

[
 "}"
] @outdent"# },
    Lang { key: "scss", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "html", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("<!--", "-->")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "htmldjango", unit: None, tab_width: 4, comments: &[], blocks: &[], pairs: &[('"', '"'), ('%', '%'), ('(', ')'), ('<', '>'), ('[', ']'), ('{', '}')], formatter: None, indents: "" },
    Lang { key: "python", unit: Some("    "), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (list)
  (tuple)
  (dictionary)
  (set)

  (if_statement)
  (for_statement)
  (while_statement)
  (with_statement)
  (try_statement)
  (match_statement)
  (case_clause)
  (import_from_statement)

  (parenthesized_expression)
  (generator_expression)
  (list_comprehension)
  (set_comprehension)
  (dictionary_comprehension)

  (tuple_pattern)
  (list_pattern)
  (argument_list)
  (parameters)
  (binary_operator)

  (function_definition)
  (class_definition)
] @indent

; Workaround for the tree-sitter grammar creating large errors when a
; try_statement is missing the except/finally clause
(ERROR
  "try"
  .
  ":" @indent @extend)
(ERROR
  .
  "def") @indent @extend
(ERROR
  (block) @indent @extend
  (#set! "scope" "all"))

[
  (if_statement)
  (for_statement)
  (while_statement)
  (with_statement)
  (try_statement)
  (match_statement)
  (case_clause)

  (function_definition)
  (class_definition)
] @extend

[
  (return_statement)
  (break_statement)
  (continue_statement)
  (raise_statement)
  (pass_statement)
] @extend.prevent-once

[
  ")"
  "]"
  "}"
] @outdent
(elif_clause
  "elif" @outdent)
(else_clause
  "else" @outdent)

(parameters
  .
  (identifier) @anchor
  (#set! "scope" "tail")) @align
(argument_list
  .
  (_) @anchor
  (#set! "scope" "tail")) @align
"# },
    Lang { key: "nickel", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('"', '"'), ('(', ')'), ('[', ']'), ('{', '}')], formatter: None, indents: r#"[
  (fun_expr)
  (let_expr)
  (match_expr)
  (ite_expr)

  (uni_record)
  (str_chunks_multi)
  "["
  "[|"
] @indent

[
  "}"
  "]"
  "|]"
] @outdent"# },
    Lang { key: "nix", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (indented_string_expression)
  (string_expression)

  ; these are all direct parents of (binding_set)
  (attrset_expression)
  (let_attrset_expression)
  (rec_attrset_expression)
  (let_expression)

  (list_expression)
  (parenthesized_expression)
] @indent


(if_expression [ "if" "then" "else" ] @align)

[
  "}"
  "]"
  ")"
] @outdent"# },
    Lang { key: "ruby", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (argument_list)
  (array)
  (begin)
  (block)
  (call)
  (class)
  (case)
  (elsif)
  (if)
  (hash)
  (method)
  (module)
  (singleton_class)
  (singleton_method)
] @indent

[
  ")"
  "}"
  "]"
  "end"
  "when"
] @outdent"# },
    Lang { key: "bash", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (function_definition)
  (if_statement)
  (for_statement)
  (while_statement)
  (case_statement)
  (pipeline)
] @indent

[
  "}"
] @outdent"# },
    Lang { key: "php", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[("/**", "*/"), ("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (array_creation_expression)
  (arguments)
  (formal_parameters)
  (compound_statement)
  (declaration_list)
  (binary_expression)
  (return_statement)
  (expression_statement)
  (switch_block)
  (anonymous_function_use_clause)
] @indent

[
  "}"
  ")"
  "]"
] @outdent"# },
    Lang { key: "php-only", unit: Some("    "), tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "blade", unit: None, tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "twig", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("{#", "#}")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "latex", unit: Some("\t"), tab_width: 4, comments: &["%"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "bibtex", unit: Some("\t"), tab_width: 4, comments: &["%"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("bibtex-tidy", &["-", "--curly", "--drop-all-caps", "--remove-empty-fields", "--sort-fields", "--sort=year,author,id", "--strip-enclosing-braces", "--trailing-commas"])), indents: "" },
    Lang { key: "lean", unit: Some("  "), tab_width: 2, comments: &["--"], blocks: &[("/-", "-/")], pairs: &[('"', '"'), ('(', ')'), ('[', ']'), ('{', '}'), ('⟨', '⟩')], formatter: None, indents: "" },
    Lang { key: "lpf", unit: None, tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "julia", unit: Some("    "), tab_width: 4, comments: &["#"], blocks: &[("#=", "=#")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (struct_definition)
  (macro_definition)
  (function_definition)
  (compound_statement)
  (if_statement)
  (try_statement)
  (for_statement)
  (while_statement)
  (let_statement)
  (quote_statement)
  (do_clause)
  (assignment)
  (for_binding)
  (call_expression)
  (parenthesized_expression)
  (tuple_expression)
  (comprehension_expression)
  (matrix_expression)
  (vector_expression)
] @indent

[
  "end"
  ")"
  "]"
  "}"
] @outdent

(argument_list
  . (_) @anchor
  (#set! "scope" "tail")) @align

(parameter_list
  . (_) @anchor
  (#set! "scope" "tail")) @align

(curly_expression
  . (_) @anchor
  (#set! "scope" "tail")) @align"# },
    Lang { key: "java", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (class_body)
  (enum_body)
  (interface_body)
  (constructor_body)
  (annotation_type_body)
  (module_body)
  (block)
  (switch_block)
  (array_initializer)
  (argument_list)
  (formal_parameters)
  (annotation_argument_list)
  (element_value_array_initializer)
] @indent

[
  "}"
  ")"
  "]"
] @outdent

; Single statement after if/while/for without brackets
(if_statement
  consequence: (_) @indent
  (#not-kind-eq? @indent "block")
  (#set! "scope" "all"))
(while_statement
  body: (_) @indent
  (#not-kind-eq? @indent "block")
  (#set! "scope" "all"))
(for_statement
  (_) @indent
  (#not-kind-eq? @indent "block")
  (#set! "scope" "all"))"# },
    Lang { key: "smali", unit: Some("    "), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (annotation_directive)
  (array_data_directive)
  (field_definition)
  (method_definition)
  (packed_switch_directive)
  (param_directive)
  (parameter_directive)
  (sparse_switch_directive)
  (subannotation_directive)
  (list)
  "\{"
] @indent

[
  ".end annotation"
  ".end array-data"
  ".end field"
  ".end method"
  ".end packed-switch"
  ".end param"
  ".end parameter"
  ".end sparse-switch"
  ".end subannotation"
  "\}"
] @outdent

[
  (ERROR)
  (comment)
] @indent.always"# },
    Lang { key: "ledger", unit: Some("    "), tab_width: 4, comments: &[";"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "beancount", unit: Some("  "), tab_width: 2, comments: &[";"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "ocaml", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("(*", "*)")], pairs: &[('"', '"'), ('(', ')'), ('[', ']'), ('{', '}')], formatter: None, indents: r#"[
  (let_binding)
  (type_binding)
  (structure)
  (signature)
  (record_declaration)
  (function_expression)
  (match_case)
] @indent

"}" @outdent
"# },
    Lang { key: "ocaml-interface", unit: Some("  "), tab_width: 2, comments: &["(**)"], blocks: &[("(*", "*)")], pairs: &[('"', '"'), ('(', ')'), ('[', ']'), ('{', '}')], formatter: None, indents: "" },
    Lang { key: "dune", unit: Some(" "), tab_width: 1, comments: &[";"], blocks: &[], pairs: &[('"', '"'), ('(', ')'), ('[', ']'), ('{', '}')], formatter: Some(("dune", &["format-dune-file"])), indents: "" },
    Lang { key: "lua", unit: Some("  "), tab_width: 2, comments: &["--"], blocks: &[("--[[", "--]]")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (function_definition)
  (function_declaration)
  (method_index_expression)
  (field)
  (if_statement)
  (for_statement)
  (repeat_statement)
  (while_statement)
  (table_constructor)
  (arguments)
  (do_statement)
] @indent

[
  "end"
  "until"
  "}"
  ")"
] @outdent"# },
    Lang { key: "teal", unit: None, tab_width: 4, comments: &["--"], blocks: &[("--[[", "--]]")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "svelte", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (element)
  (if_statement)
  (each_statement)
  (await_statement)
  (script_element)
  (style_element)
] @indent

[
  (end_tag)
  (else_statement)
  (if_end_expr)
  (each_end_expr)
  (await_end_expr)
  ">"
  "/>"
] @outdent"# },
    Lang { key: "vue", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("<!--", "-->")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "yaml", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"(block_scalar) @indent @extend

; indent sequence items only if they span more than one line, e.g.
;
; - foo:
;     bar: baz
; - quux:
;     bar: baz
;
; but not
;
; - foo
; - bar
; - baz
((block_sequence_item) @item @indent.always @extend
  (#not-one-line? @item))

; map pair where without a key
;
; foo:
((block_mapping_pair
    key: (_) @key
    !value
  ) @indent.always @extend
)

; map pair where the key and value are on different lines
;
; foo:
;   bar: baz
((block_mapping_pair
    key: (_) @key
    value: (_) @val
    (#not-same-line? @key @val)
  ) @indent.always @extend
)"# },
    Lang { key: "nestedtext", unit: Some("    "), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"(block_scalar) @indent @extend

; indent sequence items only if they span more than one line, e.g.
;
; - foo:
;     bar: baz
; - quux:
;     bar: baz
;
; but not
;
; - foo
; - bar
; - baz
((block_sequence_item) @item @indent.always @extend
  (#not-one-line? @item))

; map pair where without a key
;
; foo:
((block_mapping_pair
    key: (_) @key
    !value
  ) @indent.always @extend
)

; map pair where the key and value are on different lines
;
; foo:
;   bar: baz
((block_mapping_pair
    key: (_) @key
    value: (_) @val
    (#not-same-line? @key @val)
  ) @indent.always @extend
)

"# },
    Lang { key: "haskell", unit: Some("  "), tab_width: 2, comments: &["--"], blocks: &[("{-", "-}")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "haskell-persistent", unit: Some("  "), tab_width: 2, comments: &["--"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "purescript", unit: Some("  "), tab_width: 2, comments: &["--"], blocks: &[("{-", "-}")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("purs-tidy", &["format"])), indents: "" },
    Lang { key: "zig", unit: Some("    "), tab_width: 4, comments: &["//", "///", "//!"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("zig", &["fmt", "--stdin"])), indents: r#"[
  (block)
  (switch_expression)
  (initializer_list)
] @indent

[
  "}"
  "]"
  ")"
] @outdent"# },
    Lang { key: "tsq", unit: Some("  "), tab_width: 2, comments: &[";"], blocks: &[], pairs: &[('"', '"'), ('(', ')'), ('[', ']')], formatter: None, indents: "" },
    Lang { key: "cmake", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[("#[[", "]]")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (if_condition)
  (foreach_loop)
  (while_loop)
  (function_def)
  (macro_def)
  (normal_command)
] @indent

")" @outdent"# },
    Lang { key: "make", unit: Some("\t"), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (define_directive)
  (rule)
] @indent

[
  "endef"
] @outdent"# },
    Lang { key: "glsl", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r##"[
  (init_declarator)
  (compound_statement)
  (preproc_arg)
  (field_declaration_list)
  (case_statement)
  (conditional_expression)
  (enumerator_list)
  (struct_specifier)
  (compound_literal_expression)
] @indent

[
  "#define"
  "#ifdef"
  "#endif"
  "{"
  "}"
] @outdent"## },
    Lang { key: "perl", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (block)
  (conditional_statement)
  (loop_statement)
  (cstyle_for_statement)
  (for_statement)
  (elsif)
  (array_element_expression)
  (hash_element_expression)
  (coderef_call_expression)
  (anonymous_slice_expression)
  (slice_expression)
  (keyval_expression)
  (anonymous_array_expression)
  (anonymous_hash_expression)
  (stub_expression)
  (func0op_call_expression)
  (func1op_call_expression)
  (map_grep_expression)
  (function_call_expression)
  (method_call_expression)
  (attribute)
] @indent

[
  "}"
  "]"
  ")"
] @outdent"# },
    Lang { key: "pod", unit: None, tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "racket", unit: Some("  "), tab_width: 2, comments: &[";"], blocks: &[("#|", "|#")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"; This roughly follows the description at: https://github.com/ds26gte/scmindent#how-subforms-are-indented

; Exclude literals in the first patterns, since different rules apply for them.
; Similarly, exclude certain keywords (detected by a regular expression).
; If a list has 2 elements on the first line, it is aligned to the second element.
(list . (_) @first . (_) @anchor
  (#same-line? @first @anchor)
  (#set! "scope" "tail")
  (#not-kind-eq? @first "boolean") (#not-kind-eq? @first "character") (#not-kind-eq? @first "string") (#not-kind-eq? @first "number")
  (#not-match? @first "def.*|let.*|set!")) @align
; If the first element in a list is also a list and on a line by itself, the outer list is aligned to it
(list . (list) @anchor .
  (#set! "scope" "tail")
  (#not-kind-eq? @first "boolean") (#not-kind-eq? @first "character") (#not-kind-eq? @first "string") (#not-kind-eq? @first "number")) @align
(list . (list) @anchor . (_) @second
  (#not-same-line? @anchor @second)
  (#set! "scope" "tail")
  (#not-kind-eq? @first "boolean") (#not-kind-eq? @first "character") (#not-kind-eq? @first "string") (#not-kind-eq? @first "number")
  (#not-match? @first "def.*|let.*|set!")) @align
; If the first element in a list is not a list and on a line by itself, the outer list is aligned to
; it plus 1 additional space. This cannot currently be modelled exactly by our indent queries,
; but the following is equivalent, assuming that:
; - the indent width is 2 (the default for scheme)
; - There is no space between the opening parenthesis of the list and the first element
(list . (_) @first .
  (#not-kind-eq? @first "boolean") (#not-kind-eq? @first "character") (#not-kind-eq? @first "string") (#not-kind-eq? @first "number")
  (#not-match? @first "def.*|let.*|set!")) @indent
(list . (_) @first . (_) @second
  (#not-same-line? @first @second)
  (#not-kind-eq? @first "boolean") (#not-kind-eq? @first "character") (#not-kind-eq? @first "string") (#not-kind-eq? @first "number")
  (#not-match? @first "def.*|let.*|set!")) @indent

; If the first element in a list is a literal, align the list to it
(list . [(boolean) (character) (string) (number)] @anchor
  (#set! "scope" "tail")) @align

; If the first element is among a set of predefined keywords, align the list to this element
; plus 1 space (using the same workaround as above for now). This is a simplification since actually
; the second line of the list should be indented by 2 spaces more in some cases. Supporting this would
; be possible but require significantly more patterns.
(list . (symbol) @first
  (#match? @first "def.*|let.*|set!")) @indent


"# },
    Lang { key: "common-lisp", unit: Some("  "), tab_width: 2, comments: &[";"], blocks: &[], pairs: &[('"', '"'), ('(', ')'), ('[', ']'), ('{', '}')], formatter: None, indents: r#"; This roughly follows the description at: https://github.com/ds26gte/scmindent#how-subforms-are-indented

; Exclude literals in the first patterns, since different rules apply for them.
; Similarly, exclude certain keywords (detected by a regular expression).
; If a list has 2 elements on the first line, it is aligned to the second element.
(list . (_) @first . (_) @anchor
  (#same-line? @first @anchor)
  (#set! "scope" "tail")
  (#not-kind-eq? @first "boolean") (#not-kind-eq? @first "character") (#not-kind-eq? @first "string") (#not-kind-eq? @first "number")
  (#not-match? @first "def.*|let.*|set!")) @align
; If the first element in a list is also a list and on a line by itself, the outer list is aligned to it
(list . (list) @anchor .
  (#set! "scope" "tail")
  (#not-kind-eq? @first "boolean") (#not-kind-eq? @first "character") (#not-kind-eq? @first "string") (#not-kind-eq? @first "number")) @align
(list . (list) @anchor . (_) @second
  (#not-same-line? @anchor @second)
  (#set! "scope" "tail")
  (#not-kind-eq? @first "boolean") (#not-kind-eq? @first "character") (#not-kind-eq? @first "string") (#not-kind-eq? @first "number")
  (#not-match? @first "def.*|let.*|set!")) @align
; If the first element in a list is not a list and on a line by itself, the outer list is aligned to
; it plus 1 additional space. This cannot currently be modelled exactly by our indent queries,
; but the following is equivalent, assuming that:
; - the indent width is 2 (the default for scheme)
; - There is no space between the opening parenthesis of the list and the first element
(list . (_) @first .
  (#not-kind-eq? @first "boolean") (#not-kind-eq? @first "character") (#not-kind-eq? @first "string") (#not-kind-eq? @first "number")
  (#not-match? @first "def.*|let.*|set!")) @indent
(list . (_) @first . (_) @second
  (#not-same-line? @first @second)
  (#not-kind-eq? @first "boolean") (#not-kind-eq? @first "character") (#not-kind-eq? @first "string") (#not-kind-eq? @first "number")
  (#not-match? @first "def.*|let.*|set!")) @indent

; If the first element in a list is a literal, align the list to it
(list . [(boolean) (character) (string) (number)] @anchor
  (#set! "scope" "tail")) @align

; If the first element is among a set of predefined keywords, align the list to this element
; plus 1 space (using the same workaround as above for now). This is a simplification since actually
; the second line of the list should be indented by 2 spaces more in some cases. Supporting this would
; be possible but require significantly more patterns.
(list . (symbol) @first
  (#match? @first "def.*|let.*|set!")) @indent


"# },
    Lang { key: "comment", unit: None, tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "wesl", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "wgsl", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "llvm", unit: Some("  "), tab_width: 2, comments: &[";"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (function_body)
  (instruction)
] @indent

"}" @outdent"# },
    Lang { key: "llvm-mir", unit: Some("  "), tab_width: 2, comments: &[";"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"(basic_block) @indent

(label) @outdent"# },
    Lang { key: "tablegen", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"(statement) @indent

"}" @outdent"# },
    Lang { key: "mail", unit: None, tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "markdown", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("<!--", "-->")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "markdown-rustdoc", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("<!--", "-->")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "markdown-inline", unit: None, tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "djot", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("{%", "%}")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "dart", unit: Some("  "), tab_width: 2, comments: &["//", "///"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"; things surrounded by ({[]})
[
  (template_substitution)
  (list_literal)
  (set_or_map_literal)
  (parenthesized_expression)
  (arguments)
  (index_selector)
  (block)
  (assertion_arguments)
  (switch_block)
  (catch_parameters)
  (for_loop_parts)
  (configuration_uri_condition)
  (enum_body)
  (class_body)
  (extension_body)
  (parameter_type_list)
  (optional_positional_parameter_types)
  (named_parameter_types)
  (formal_parameter_list)
  (optional_formal_parameters)
] @indent

; control flow statement which accept one line as body

(for_statement
  body: _ @indent
  (#not-kind-eq? @indent block)
  (#set! "scope" "all")
)

(while_statement
  body: _ @indent
  (#not-kind-eq? @indent block)
  (#set! "scope" "all")
)

(do_statement
  body: _ @indent
  (#not-kind-eq? @indent block)
  (#set! "scope" "all")
)

(if_statement
  consequence: _ @indent
  (#not-kind-eq? @indent block)
  (#set! "scope" "all")
)
(if_statement
  alternative: _ @indent
  (#not-kind-eq? @indent if_statement)
  (#not-kind-eq? @indent block)
  (#set! "scope" "all")
)
(if_statement
  "else" @else
  alternative: (if_statement) @indent
  (#not-same-line? @indent @else)
  (#set! "scope" "all")
)

(if_element
  consequence: _ @indent
  (#set! "scope" "all")
)
(if_element
  alternative: _ @indent
  (#not-kind-eq? @indent if_element)
  (#set! "scope" "all")
)
(if_element
  "else" @else
  alternative: (if_element) @indent
  (#not-same-line? @indent @else)
  (#set! "scope" "all")
)

(for_element
  body: _ @indent
  (#set! "scope" "all")
)

; simple statements
[
  (local_variable_declaration)
  (break_statement)
  (continue_statement)
  (return_statement)
  (yield_statement)
  (yield_each_statement)
  (expression_statement)
] @indent

[
  "}"
  "]"
  ")"
] @outdent
"# },
    Lang { key: "scala", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (block)
  (arguments)
  (parameter)
  (class_definition)
  (trait_definition)
  (object_definition)
  (function_definition)
  (val_definition)
  (import_declaration)
  (while_expression)
  (do_while_expression)
  (for_expression)
  (try_expression)
  (match_expression)
] @indent

[
  "}"
  "]"
  ")"
] @outdent"# },
    Lang { key: "dockerfile", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "docker-compose", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"(block_scalar) @indent @extend

; indent sequence items only if they span more than one line, e.g.
;
; - foo:
;     bar: baz
; - quux:
;     bar: baz
;
; but not
;
; - foo
; - bar
; - baz
((block_sequence_item) @item @indent.always @extend
  (#not-one-line? @item))

; map pair where without a key
;
; foo:
((block_mapping_pair
    key: (_) @key
    !value
  ) @indent.always @extend
)

; map pair where the key and value are on different lines
;
; foo:
;   bar: baz
((block_mapping_pair
    key: (_) @key
    value: (_) @val
    (#not-same-line? @key @val)
  ) @indent.always @extend
)

"# },
    Lang { key: "git-commit", unit: Some("    "), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "git-notes", unit: Some("    "), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "diff", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "git-rebase", unit: Some("\t"), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "regex", unit: None, tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "git-config", unit: Some("\t"), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "git-attributes", unit: None, tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "git-ignore", unit: None, tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "graphql", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[("\\\"\\\"\\\"", "\\\"\\\"\\\"")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "elm", unit: Some("    "), tab_width: 4, comments: &["--"], blocks: &[("{-", "-}")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "iex", unit: None, tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "rescript", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "erlang", unit: Some("    "), tab_width: 4, comments: &["%%"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "kotlin", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (class_body)
  (enum_class_body)
  (lambda_literal)

  ; _block is hidden in the grammar, so list all public wrappers explicitly.
  (function_body)
  (anonymous_initializer)
  (control_structure_body)
  (secondary_constructor)
  (try_expression)
  (catch_block)
  (finally_block)

  (property_declaration)
  (assignment)

  (when_expression)
  (call_expression)
  (if_expression)

  ; Binary expressions
  (multiplicative_expression)
  (additive_expression)
  (range_expression)
  (infix_expression)
  (elvis_expression)
  (check_expression)
  (comparison_expression)
  (equality_expression)
  (comparison_expression)
  (equality_expression)
  (conjunction_expression)
  (disjunction_expression)

  (call_suffix)
  (function_value_parameters)
] @indent

[
  "}"
  ")"
  "]"
] @outdent"# },
    Lang { key: "hcl", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (object)
  (block)
  (tuple)
  (for_tuple_expr)
  (for_object_expr)
] @indent

[
  (object_end)
  (block_end)
  (tuple_end)
] @outdent"# },
    Lang { key: "tfvars", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (object)
  (block)
  (tuple)
  (for_tuple_expr)
  (for_object_expr)
] @indent

[
  (object_end)
  (block_end)
  (tuple_end)
] @outdent

"# },
    Lang { key: "org", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "solidity", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "gleam", unit: Some("  "), tab_width: 2, comments: &["//", "///", "////"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "quarto", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("<!--", "-->")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "ron", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (array)
  (map)
  (tuple)
  (struct)
] @indent

[
  "}"
  "]"
  ")"
] @outdent"# },
    Lang { key: "robot", unit: Some(" "), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "r", unit: Some("  "), tab_width: 2, comments: &["#", "#'"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "rmarkdown", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("<!--", "-->")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "swift", unit: None, tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("swift-format", &[])), indents: "" },
    Lang { key: "erb", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("<!--", "-->")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "ejs", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("<!--", "-->")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "eex", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("<!--", "-->")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "heex", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("<!--", "-->")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "sql", unit: Some("    "), tab_width: 4, comments: &["--"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "gdscript", unit: Some("\t"), tab_width: 4, comments: &["#", "##"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("gdformat", &["-"])), indents: r#"[
  (if_statement)
  (for_statement)
  (while_statement)
  (match_statement)
  (pattern_section)

  (function_definition)
  (lambda)
  (constructor_definition)
  (class_definition)
  (enum_definition)

  (dictionary (_))
  (array (_))
  (setget)
] @indent

[
  (if_statement)
  (for_statement)
  (while_statement)
  (match_statement)
  (pattern_section)

  (function_definition)
  (class_definition)
] @extend

[
  (return_statement)
  (break_statement)
  (continue_statement)
  (pass_statement)
] @extend.prevent-once
"# },
    Lang { key: "godot-resource", unit: Some("\t"), tab_width: 4, comments: &[";"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "nu", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "devicetree", unit: Some("\t"), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "cairo", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (use_list)
  (block)
  (match_block)
  (arguments)
  (parameters)
  (declaration_list)
  (field_declaration_list)
  (field_initializer_list)
  (struct_pattern)
  (tuple_pattern)
  (unit_expression)
  (enum_variant_list)
  (call_expression)
  (binary_expression)
  (field_expression)
  (tuple_expression)
  (array_expression)

  (token_tree)
] @indent

[
  "}"
  "]"
  ")"
] @outdent

; Indent the right side of assignments.
; The #not-same-line? predicate is required to prevent an extra indent for e.g.
; an else-clause where the previous if-clause starts on the same line as the assignment.
(assignment_expression
  .
  (_) @expr-start
  right: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(compound_assignment_expr
  .
  (_) @expr-start
  right: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(let_declaration
  "let" @expr-start
  value: (_) @indent
  alternative: (_)? @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(let_condition
  .
  (_) @expr-start
  value: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(if_expression
  .
  (_) @expr-start
  condition: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(field_pattern
  .
  (_) @expr-start
  pattern: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
; Indent type aliases that span multiple lines, similar to
; regular assignment expressions
(type_item
  .
  (_) @expr-start
  type: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)

; Some field expressions where the left part is a multiline expression are not
; indented by cargo fmt.
; Because this multiline expression might be nested in an arbitrary number of
; field expressions, this can only be matched using a Regex.
(field_expression
  value: (_) @val
  "." @outdent
  ; Check whether the first line ends with `(`, `{` or `[` (up to whitespace).
  (#match? @val "(\\A[^\\n\\r]+(\\(|\\{|\\[)[\\t ]*(\\n|\\r))")
)
; Same as above, but with an additional `call_expression`. This is required since otherwise
; the arguments of the function call won't be outdented.
(call_expression
  function: (field_expression
    value: (_) @val
    "." @outdent
    (#match? @val "(\\A[^\\n\\r]+(\\(|\\{|\\[)[\\t ]*(\\n|\\r))")
  )
  arguments: (_) @outdent
)


; Indent if guards in patterns.
; Since the tree-sitter grammar doesn't create a node for the if expression,
; it's not possible to do this correctly in all cases. Indenting the tail of the
; whole pattern whenever it contains an `if` only fails if the `if` appears after
; the second line of the pattern (which should only rarely be the case)
(match_pattern
  .
  (_) @expr-start
  "if" @pattern-guard
  (#not-same-line? @expr-start @pattern-guard)
) @indent

; Align closure parameters if they span more than one line
(closure_parameters
  "|"
  .
  (_) @anchor
  (_) @expr-end
  .
  (#not-same-line? @anchor @expr-end)
) @align

(for_expression
  "in" @in
  .
  (_) @indent
  (#not-same-line? @in @indent)
  (#set! "scope" "all")
)  "# },
    Lang { key: "cpon", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (meta)
  (map)
  (imap)
  (array)
] @indent

[
  "]"
  "}"
  ">"
] @outdent"# },
    Lang { key: "odin", unit: Some("\t"), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("odinfmt", &["-stdin"])), indents: r#"[
  (block)
  (enum_declaration)
  (union_declaration)
  (struct_declaration)
  (struct)
  (parameters)
  (tuple_type)
  (struct_type)
  (call_expression)
  (switch_case)
] @indent

[
 ")"
 "]"
] @outdent

; Have to do all closing brackets separately because the one for switch statements shouldn't end.
(block "}" @outdent)
(enum_declaration "}" @outdent)
(union_declaration "}" @outdent)
(struct_declaration "}" @outdent)
(struct "}" @outdent)
(struct_type "}" @outdent)"# },
    Lang { key: "meson", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"; Indentation queries for helix
[
  (function_expression)
  (array_literal)
  (dictionary_literal)
  (selection_statement)
  (iteration_statement)
] @indent

; question - what about else, elif
[
  ")"
  "]"
  "}"
  (endif)
  (endforeach)
] @outdent"# },
    Lang { key: "sshclientconfig", unit: None, tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "scheme", unit: Some("  "), tab_width: 2, comments: &[";"], blocks: &[], pairs: &[('"', '"'), ('(', ')'), ('[', ']'), ('{', '}')], formatter: None, indents: r#"; This roughly follows the description at: https://github.com/ds26gte/scmindent#how-subforms-are-indented

; Exclude literals in the first patterns, since different rules apply for them.
; Similarly, exclude certain keywords (detected by a regular expression).
; If a list has 2 elements on the first line, it is aligned to the second element.
(list . (_) @first . (_) @anchor
  (#same-line? @first @anchor)
  (#set! "scope" "tail")
  (#not-kind-eq? @first "boolean") (#not-kind-eq? @first "character") (#not-kind-eq? @first "string") (#not-kind-eq? @first "number")
  (#not-match? @first "def.*|let.*|set!")) @align
; If the first element in a list is also a list and on a line by itself, the outer list is aligned to it
(list . (list) @anchor .
  (#set! "scope" "tail")
  (#not-kind-eq? @first "boolean") (#not-kind-eq? @first "character") (#not-kind-eq? @first "string") (#not-kind-eq? @first "number")) @align
(list . (list) @anchor . (_) @second
  (#not-same-line? @anchor @second)
  (#set! "scope" "tail")
  (#not-kind-eq? @first "boolean") (#not-kind-eq? @first "character") (#not-kind-eq? @first "string") (#not-kind-eq? @first "number")
  (#not-match? @first "def.*|let.*|set!")) @align
; If the first element in a list is not a list and on a line by itself, the outer list is aligned to
; it plus 1 additional space. This cannot currently be modelled exactly by our indent queries,
; but the following is equivalent, assuming that:
; - the indent width is 2 (the default for scheme)
; - There is no space between the opening parenthesis of the list and the first element
(list . (_) @first .
  (#not-kind-eq? @first "boolean") (#not-kind-eq? @first "character") (#not-kind-eq? @first "string") (#not-kind-eq? @first "number")
  (#not-match? @first "def.*|let.*|set!")) @indent
(list . (_) @first . (_) @second
  (#not-same-line? @first @second)
  (#not-kind-eq? @first "boolean") (#not-kind-eq? @first "character") (#not-kind-eq? @first "string") (#not-kind-eq? @first "number")
  (#not-match? @first "def.*|let.*|set!")) @indent

; If the first element in a list is a literal, align the list to it
(list . [(boolean) (character) (string) (number)] @anchor
  (#set! "scope" "tail")) @align

; If the first element is among a set of predefined keywords, align the list to this element
; plus 1 space (using the same workaround as above for now). This is a simplification since actually
; the second line of the list should be indented by 2 spaces more in some cases. Supporting this would
; be possible but require significantly more patterns.
(list . (symbol) @first
  (#match? @first "def.*|let.*|set!")) @indent
"# },
    Lang { key: "v", unit: Some("\t"), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (struct_declaration)
  (function_declaration)
  (if_expression)
  (match_expression)
  (for_statement)
  (unsafe_expression)
  (var_declaration)
  (const_declaration)
] @indent

[
  "]"
  ")"
  "}"
] @outdent"# },
    Lang { key: "verilog", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "edoc", unit: Some("    "), tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "jsdoc", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "openscad", unit: Some("\t"), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "prisma", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "clojure", unit: Some("  "), tab_width: 2, comments: &[";"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "starlark", unit: Some("    "), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (list)
  (tuple)
  (dictionary)
  (set)

  (if_statement)
  (for_statement)
  (while_statement)
  (with_statement)
  (try_statement)
  (match_statement)
  (case_clause)
  (import_from_statement)

  (parenthesized_expression)
  (generator_expression)
  (list_comprehension)
  (set_comprehension)
  (dictionary_comprehension)

  (tuple_pattern)
  (list_pattern)
  (argument_list)
  (parameters)
  (binary_operator)

  (function_definition)
  (class_definition)
] @indent

; Workaround for the tree-sitter grammar creating large errors when a
; try_statement is missing the except/finally clause
(ERROR
  "try"
  .
  ":" @indent @extend)
(ERROR
  .
  "def") @indent @extend
(ERROR
  (block) @indent @extend
  (#set! "scope" "all"))

[
  (if_statement)
  (for_statement)
  (while_statement)
  (with_statement)
  (try_statement)
  (match_statement)
  (case_clause)

  (function_definition)
  (class_definition)
] @extend

[
  (return_statement)
  (break_statement)
  (continue_statement)
  (raise_statement)
  (pass_statement)
] @extend.prevent-once

[
  ")"
  "]"
  "}"
] @outdent
(elif_clause
  "elif" @outdent)
(else_clause
  "else" @outdent)

(parameters
  .
  (identifier) @anchor
  (#set! "scope" "tail")) @align
(argument_list
  .
  (_) @anchor
  (#set! "scope" "tail")) @align


"# },
    Lang { key: "elvish", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "fortran", unit: Some("    "), tab_width: 4, comments: &["!"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (module)
  (program)
  (subroutine)
  (function)
  ; (interface)
  (if_statement)
  (do_loop_statement)
  (where_statement)
  (derived_type_definition)
  (enum)
] @indent

[
  (end_module_statement)
  (end_program_statement)
  (end_subroutine_statement)
  (end_function_statement)
  ; (end_interface_statement)
  (end_if_statement)
  (end_do_loop_statement)
  (else_clause)
  (elseif_clause)
  (end_type_statement)
  (end_enum_statement)
  (end_where_statement)
] @outdent"# },
    Lang { key: "ungrammar", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "dot", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "cue", unit: Some("\t"), tab_width: 4, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("cue", &["fmt", "-"])), indents: "" },
    Lang { key: "slang", unit: Some("  "), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"


[
  (interface_specifier)
  (extension_specifier)
] @indent"# },
    Lang { key: "slint", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (anon_struct_block)
  (assignment_block)
  (block)
  (enum_block)
  (global_block)
  (imperative_block)
  (struct_block)
] @indent

"}" @outdent"# },
    Lang { key: "task", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "xit", unit: Some("    "), tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "esdl", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "pascal", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("{", "}")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "sml", unit: None, tab_width: 4, comments: &[], blocks: &[("(*", "*)")], pairs: &[('"', '"'), ('(', ')'), ('[', ']'), ('{', '}')], formatter: None, indents: "" },
    Lang { key: "jsonnet", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "ada", unit: Some("   "), tab_width: 3, comments: &["--"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "astro", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("<!--", "-->")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "bass", unit: Some("  "), tab_width: 2, comments: &[";"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "d", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("dfmt", &[])), indents: r#"[
  (parameters)
  (template_parameters)
  (expression_statement)
  (aggregate_body)
  (function_body)
  (scope_statement)
  (block_statement)
  (case_statement)
] @indent

[
  (case)
  (default)
  "}"
  "]"
] @outdent"# },
    Lang { key: "vhs", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "kdl", unit: None, tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("kdlfmt", &["format", "-"])), indents: r#"(node_children) @indent

 "}" @outdent"# },
    Lang { key: "xml", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("<!--", "-->")], pairs: &[('"', '"'), ('\'', '\''), ('(', ')'), ('<', '>'), ('[', ']'), ('{', '}')], formatter: None, indents: r#"(element) @indent"# },
    Lang { key: "dtd", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("<!--", "-->")], pairs: &[('"', '"'), ('\'', '\''), ('(', ')'), ('<', '>'), ('[', ']')], formatter: None, indents: "" },
    Lang { key: "wit", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('"', '"'), ('\'', '\''), ('(', ')'), ('<', '>'), ('[', ']'), ('{', '}')], formatter: None, indents: r#"[
  (use_items)
  (fields)
  (variant_items)
  (variant_payload)
  (flags)
  (enum_items)
  (union_items)
  (args)
  (resource_items)
] @indent

[ "}" ")" ] @outdent"# },
    Lang { key: "env", unit: Some("\t"), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "systemd", unit: None, tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "ini", unit: Some("\t"), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "bicep", unit: Some(" "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "qml", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (enum_body)
  (ui_object_initializer)
] @indent

"}" @outdent"# },
    Lang { key: "mermaid", unit: Some("    "), tab_width: 4, comments: &["%%"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "matlab", unit: Some("  "), tab_width: 2, comments: &["%"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (arguments_statement)
  (if_statement)
  (for_statement)
  (while_statement)
  (switch_statement)
  (try_statement)
  (function_definition)
  (class_definition)
  (enumeration)
  (events)
  (methods)
  (properties)
] @indent

[
  (elseif_clause)
  (else_clause)
  (case_clause)
  (otherwise_clause)
  (catch_clause)
] @indent @extend

[ "end" ] @outdent"# },
    Lang { key: "ponylang", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"; queries for helix to do automatic indentation upon hitting enter
; TODO: needs more work, cover more cases
[
  (entity)
  (method)
  (behavior)
  (constructor)
  (block)
  (tuple)
  (grouped)
] @indent
(match_case body: (block) @indent)
; ffi_call and call
(_ arguments: (_) @indent)
(assignment right: (_) @indent
 (#set! "scope" "all")
)

[
  (params)
  (object)
  ("if")
] @extend
(lambda params: (_) @extend)

[
  "end"
  "}"
  "]"
  ")"
  "|"
] @outdent"# },
    Lang { key: "dhall", unit: Some("  "), tab_width: 2, comments: &["--"], blocks: &[("{-", "-}")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("dhall", &["format"])), indents: "" },
    Lang { key: "sage", unit: Some("    "), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "msbuild", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("<!--", "-->")], pairs: &[('"', '"'), ('\'', '\''), ('(', ')'), ('<', '>'), ('[', ']'), ('{', '}')], formatter: None, indents: r#"(element) @indent

"# },
    Lang { key: "pem", unit: None, tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "passwd", unit: None, tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "hosts", unit: None, tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "uxntal", unit: None, tab_width: 4, comments: &[], blocks: &[("(", ")")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "yuck", unit: Some("  "), tab_width: 2, comments: &[";"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "prql", unit: Some("    "), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "po", unit: None, tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "nasm", unit: Some("        "), tab_width: 8, comments: &[";"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "rst", unit: None, tab_width: 4, comments: &[".."], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "capnp", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (annotation_targets)
  (const_list)
  (enum)
  (interface)
  (implicit_generics)
  (generics)
  (group)
  (method_parameters)
  (named_return_types)
  (struct)
  (struct_shorthand)
  (union)
] @indent

[
  "}"
  ")"
] @outdent"# },
    Lang { key: "smithy", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "vhdl", unit: Some("  "), tab_width: 2, comments: &["--"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "rego", unit: None, tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "hurl", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("hurlfmt", &[])), indents: r#"[
  (json_object)
  (json_array)
  (xml_tag)
] @indent

[
  "}"
  "]"
  (xml_close_tag)
] @outdent"# },
    Lang { key: "markdoc", unit: None, tab_width: 4, comments: &[], blocks: &[("<!--", "-->")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "opencl", unit: None, tab_width: 4, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (compound_statement)
  (declaration_list)
  (field_declaration_list)
  (enumerator_list)
  (parameter_list)
  (init_declarator)
  (expression_statement)
] @indent

[
  "case"
  "}"
  "]"
  ")"
] @outdent

(if_statement
  consequence: (_) @indent
  (#not-kind-eq? @indent "compound_statement")
  (#set! "scope" "all"))
(while_statement
  body: (_) @indent
  (#not-kind-eq? @indent "compound_statement")
  (#set! "scope" "all"))
(do_statement
  body: (_) @indent
  (#not-kind-eq? @indent "compound_statement")
  (#set! "scope" "all"))
(for_statement
  ")"
  (_) @indent
  (#not-kind-eq? @indent "compound_statement")
  (#set! "scope" "all"))

(parameter_list
  . (parameter_declaration) @anchor
  (#set! "scope" "tail")) @align
(argument_list
  . (_) @anchor
  (#set! "scope" "tail")) @align
; These are a bit opinionated since some people just indent binary/ternary expressions spanning multiple lines.
; Since they are only triggered when a newline is inserted into an already complete binary/ternary expression,
; this should happen rarely, so it is not a big deal either way.
; Additionally, adding these queries has the advantage of preventing such continuation lines from being used
; as the baseline when the `hybrid` indent heuristic is used (which is desirable since their indentation is so inconsistent). 
(binary_expression
  (#set! "scope" "tail")) @anchor @align
(conditional_expression
  "?" @anchor
  (#set! "scope" "tail")) @align

"# },
    Lang { key: "just", unit: Some("    "), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"; This query specifies how to auto-indent logical blocks.
;
; Better documentation with diagrams is in https://docs.helix-editor.com/guides/indent.html

[
  (recipe)
  (string)
  (external_command)
] @indent @extend"# },
    Lang { key: "gn", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("gn", &["format", "--stdin"])), indents: "" },
    Lang { key: "forth", unit: Some("   "), tab_width: 3, comments: &["\\\\"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "fsharp", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[("(*", "*)")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "t32", unit: Some("  "), tab_width: 2, comments: &[";"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "webc", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("<!--", "-->")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "typst", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('"', '"'), ('$', '$'), ('(', ')'), ('[', ']'), ('{', '}')], formatter: None, indents: "" },
    Lang { key: "jjdescription", unit: Some("  "), tab_width: 2, comments: &["JJ:"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "jq", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "unison", unit: Some("    "), tab_width: 4, comments: &["--"], blocks: &[], pairs: &[('"', '"'), ('(', ')'), ('[', ']'), ('`', '`'), ('{', '}')], formatter: None, indents: r#"[
  (term_definition)
  (pattern)
  (exp_if)
  (constructor)
  (delay_block)
  (type_signature)
] @indent

[(kw_then) (kw_else) (cases)] @indent.always @extend"# },
    Lang { key: "todotxt", unit: None, tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("sort", &[])), indents: "" },
    Lang { key: "strace", unit: None, tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "gemini", unit: None, tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "agda", unit: Some("  "), tab_width: 2, comments: &["--"], blocks: &[], pairs: &[('"', '"'), ('\'', '\''), ('(', ')'), ('[', ']'), ('{', '}')], formatter: None, indents: "" },
    Lang { key: "templ", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "dbml", unit: Some("  "), tab_width: 2, comments: &[";"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "bitbake", unit: None, tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "log", unit: None, tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "hoon", unit: Some("  "), tab_width: 2, comments: &["::"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "hocon", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (object)
  (array)
] @indent

[
  "]"
  "}"
] @outdent
"# },
    Lang { key: "koka", unit: Some("  "), tab_width: 8, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (appexpr ["[" "("]) ; Applications.
  (atom ["[" "("]) ; Lists and tuples.
  (program (moduledecl "{")) ; Braced module declarations.
  (funbody)
  (block)
  (handlerexpr)
  (opclausex)
] @indent

[
  (typedecl
    [(typeid) (opdecls)]) ; Avoid matching single-operation effects.
  (externdecl)
  (matchexpr)
  (matchrule)

  ; For ifexprs, branches (once they exist) will contain blocks if they're
  ; indented so we just need to make sure the initial indent happens when we're
  ; creating them.
  "then"
  "else"
] @indent @extend

(matchrule "->" @indent @extend)

; Handling for error recovery.
(ERROR "fun") @indent @extend
(ERROR "match") @indent @extend
(ERROR "->" @indent.always @extend)

; Don't outdent on function parameter declarations.
(atom ")" @outdent @extend.prevent-once)

[
  "]"
  "}"
] @outdent @extend.prevent-once"# },
    Lang { key: "tact", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[], pairs: &[('"', '"'), ('(', ')'), ('<', '>'), ('{', '}')], formatter: None, indents: r#"; indent
; ------

[
  ; (..., ...)
  (parameter_list)
  (argument_list)

  ; {..., ...}
  (instance_argument_list)

  ; {...; ...}
  (message_body)
  (struct_body)
  (contract_body)
  (trait_body)
  (function_body)
  (block_statement)

  ; misc.
  (binary_expression)
  (return_statement)
] @indent

; outdent
; -------

[
  "}"
  ")"
  ">"
] @outdent

; indent.always
; outdent.always
; align
; extend
; extend.prevent-once"# },
    Lang { key: "pkl", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"; Copyright © 2024 Apple Inc. and the Pkl project authors. All rights reserved.
;
; Licensed under the Apache License, Version 2.0 (the "License");
; you may not use this file except in compliance with the License.
; You may obtain a copy of the License at
;
;     https://www.apache.org/licenses/LICENSE-2.0
;
; Unless required by applicable law or agreed to in writing, software
; distributed under the License is distributed on an "AS IS" BASIS,
; WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
; See the License for the specific language governing permissions and
; limitations under the License.

; this definition is imprecise in that 
; * any qualified or unqualified call to a method named "Regex" is considered a regex
; * string delimiters are considered part of the regex
[
  (objectBody)
  (classBody)
  (ifExpr)
  (mlStringLiteral) ; This isn't perfect; newlines are too indented but it's better than if omitted.
] @indent"# },
    Lang { key: "fidl", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[], pairs: &[('"', '"'), ('(', ')'), ('<', '>'), ('{', '}')], formatter: None, indents: "" },
    Lang { key: "powershell", unit: Some("    "), tab_width: 4, comments: &["#"], blocks: &[("<#", "#>")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "ld", unit: Some("  "), tab_width: 2, comments: &[], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (sections)
  (memory)
  (section)
  (phdrs)
  (overlay_section)
  (version)
  (vers_node)
  (vers_defns)
] @indent

"}" @outdent @extend.prevent-once"# },
    Lang { key: "hyprlang", unit: None, tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"(section) @indent

(section
  "}" @outdent)

"}" @extend"# },
    Lang { key: "tcl", unit: None, tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
 (braced_word_simple)
 (namespace)
 (command)
 (conditional)
 (foreach)
 (while)
 (try)
 (procedure)
 (command_substitution)
 ] @indent

[ "}" "]" ] @outdent"# },
    Lang { key: "supercollider", unit: Some("\t"), tab_width: 4, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "pkgbuild", unit: None, tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (function_definition)
  (if_statement)
  (for_statement)
  (while_statement)
  (case_statement)
  (pipeline)
] @indent

[
  "}"
] @outdent

"# },
    Lang { key: "glimmer", unit: None, tab_width: 4, comments: &[], blocks: &[("{{!", "}}")], pairs: &[('"', '"'), ('\'', '\''), ('(', ')'), ('<', '>'), ('{', '}')], formatter: Some(("prettier", &["--parser", "glimmer"])), indents: "" },
    Lang { key: "ohm", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/"), ("/**", "*/")], pairs: &[('"', '"'), ('(', ')'), ('<', '>'), ('{', '}')], formatter: None, indents: r#"; See: https://docs.helix-editor.com/guides/indent.html

; indent
; ------

[
  ; <..., ...>
  (formals)
  (params)

  ; (...| ...)
  (alt)
] @indent

; outdent
; -------

[
  "}"
  ")"
  ">"
] @outdent

; align
; -----

; | ... | ...
(rule_body
  . (top_level_term) @anchor
  (#set! "scope" "tail")) @align

; N/A or unused:
; --------------
; indent.always
; outdent.always
; extend
; extend.prevent-once"# },
    Lang { key: "earthfile", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"(target) @indent"# },
    Lang { key: "adl", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[], pairs: &[('"', '"'), ('<', '>'), ('{', '}')], formatter: None, indents: r#"[
  (struct)
  (union)
  
  (array)
  (object)
] @indent

; [
;  "}"
;  "]"
; ] @outdent"# },
    Lang { key: "ldif", unit: None, tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "xtc", unit: None, tab_width: 4, comments: &[";"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "move", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "pest", unit: Some("    "), tab_width: 4, comments: &["//", "///", "//!"], blocks: &[("/*", "*/")], pairs: &[('"', '"'), ('(', ')'), ('[', ']'), ('{', '}')], formatter: None, indents: r#"[
  (expression)
] @indent

[
  "]"
  "}"
  ")"
] @outdent"# },
    Lang { key: "elisp", unit: None, tab_width: 4, comments: &[";"], blocks: &[], pairs: &[('"', '"'), ('(', ')')], formatter: None, indents: "" },
    Lang { key: "gjs", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('"', '"'), ('\'', '\''), ('(', ')'), ('<', '>'), ('{', '}')], formatter: None, indents: r#"



[
  (array)
  (object)
  (arguments)
  (formal_parameters)

  (statement_block)
  (switch_statement)
  (object_pattern)
  (class_body)
  (named_imports)

  (binary_expression)
  (return_statement)
  (template_substitution)
  (export_clause)
] @indent

[
  (switch_case)
  (switch_default)
] @indent @extend

[
  "}"
  "]"
  ")"
] @outdent

"# },
    Lang { key: "gts", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('"', '"'), ('\'', '\''), ('(', ')'), ('<', '>'), ('{', '}')], formatter: None, indents: r#"

[
  (enum_declaration) 
  (interface_declaration)
  (object_type)
] @indent

[
  (array)
  (object)
  (arguments)
  (formal_parameters)

  (statement_block)
  (switch_statement)
  (object_pattern)
  (class_body)
  (named_imports)

  (binary_expression)
  (return_statement)
  (template_substitution)
  (export_clause)
] @indent

[
  (switch_case)
  (switch_default)
] @indent @extend

[
  "}"
  "]"
  ")"
] @outdent

"# },
    Lang { key: "gherkin", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "thrift", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "circom", unit: Some("    "), tab_width: 4, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "snakemake", unit: Some("  "), tab_width: 2, comments: &["#", "##"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("snakefmt", &["-"])), indents: r#"[
  (list)
  (tuple)
  (dictionary)
  (set)

  (if_statement)
  (for_statement)
  (while_statement)
  (with_statement)
  (try_statement)
  (match_statement)
  (case_clause)
  (import_from_statement)

  (parenthesized_expression)
  (generator_expression)
  (list_comprehension)
  (set_comprehension)
  (dictionary_comprehension)

  (tuple_pattern)
  (list_pattern)
  (argument_list)
  (parameters)
  (binary_operator)

  (function_definition)
  (class_definition)
] @indent

; Workaround for the tree-sitter grammar creating large errors when a
; try_statement is missing the except/finally clause
(ERROR
  "try"
  .
  ":" @indent @extend)
(ERROR
  .
  "def") @indent @extend
(ERROR
  (block) @indent @extend
  (#set! "scope" "all"))

[
  (if_statement)
  (for_statement)
  (while_statement)
  (with_statement)
  (try_statement)
  (match_statement)
  (case_clause)

  (function_definition)
  (class_definition)
] @extend

[
  (return_statement)
  (break_statement)
  (continue_statement)
  (raise_statement)
  (pass_statement)
] @extend.prevent-once

[
  ")"
  "]"
  "}"
] @outdent
(elif_clause
  "elif" @outdent)
(else_clause
  "else" @outdent)

(parameters
  .
  (identifier) @anchor
  (#set! "scope" "tail")) @align
(argument_list
  .
  (_) @anchor
  (#set! "scope" "tail")) @align




[
  (rule_definition)
  (checkpoint_definition)
  (rule_inheritance)
  (module_definition)
] @indent

[
  (rule_definition)
  (checkpoint_definition)
  (rule_inheritance)
  (module_definition)
] @extend


(directive) @indent
(directive) @extend

(rule_import
  "with"
  ":") @indent
(rule_import
  "with"
  ":") @extend"# },
    Lang { key: "cylc", unit: Some("    "), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (top_section)
  (sub_section_1)
  (sub_section_2)
  (graph_section)
  (runtime_section)
  (task_section)
] @indent

[
  (top_section)
  (sub_section_1)
  (sub_section_2)
  (graph_section)
  (runtime_section)
  (task_section)
] @extend

(line_continuation) @indent.always"# },
    Lang { key: "quint", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "spade", unit: Some("    "), tab_width: 4, comments: &["//", "///"], blocks: &[("/*", "*/"), ("/**", "*/")], pairs: &[('"', '"'), ('(', ')'), ('<', '>'), ('[', ']'), ('{', '}')], formatter: None, indents: r#"
[
  (unit_definition)
  (struct_definition)
  (enum_definition)
  (enum_member)
  (impl)
  (mod)
  (argument_list)
  (let_binding)
  (block)
  (tuple_literal)
  (array_literal)
  (paren_expression)
  (turbofish)
  (generic_parameters)
  (named_unpack)
  (positional_unpack)
  (tuple_pattern)
] @indent

[
  "}"
  "]"
  ")"
] @outdent
"# },
    Lang { key: "koto", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[("#-", "-#")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (list)
  (map)
  (tuple)
] @indent

[
  (for)
  (else_if)
  (else)
  (match)
  (switch)
  (until)
  (while)
] @indent @extend

(assign
  "=" @indent @extend
  !rhs
)
(assign
  "=" @indent @extend
  rhs: (_) @anchor
  (#not-same-line? @indent @anchor)
)

(if
  condition: (_) @indent @extend
  !then
)
(if
  condition: (_) @indent @extend
  then: (_) @anchor
  (#not-same-line? @indent @anchor)
)

(function
  (args) @indent @extend
  !body
)
(function
  (args) @indent @extend
  body: (_) @anchor
  (#not-same-line? @indent @anchor)
)

(match_arm
  "then" @indent @extend
  !then
)
(match_arm
  "then" @indent @extend
  then: (_) @anchor
  (#not-same-line? @indent @anchor)
)

[
  "}"
  "]"
  ")"
] @outdent"# },
    Lang { key: "gpr", unit: Some("   "), tab_width: 3, comments: &["--"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "vento", unit: Some("    "), tab_width: 4, comments: &[], blocks: &[("{{#", "#}}")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "codeql", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "gren", unit: Some("    "), tab_width: 4, comments: &["--"], blocks: &[("{-", "-}")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "ghostty", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "tera", unit: Some("    "), tab_width: 4, comments: &[], blocks: &[("{#", "#}"), ("{#-", "-#}"), ("{#", "-#}"), ("{#-", "#}")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "fga", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (source_file)
  (type_declaration)
  (relations)
  (condition_declaration)
] @indent

"}" @outdent"# },
    Lang { key: "csv", unit: None, tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "yara", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "ink", unit: Some("\t"), tab_width: 4, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "sourcepawn", unit: Some("  "), tab_width: 4, comments: &["//"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "tlaplus", unit: Some(" "), tab_width: 4, comments: &["\\\\*"], blocks: &[("(*", "*)")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("tlafmt", &["--stdin"])), indents: "" },
    Lang { key: "werk", unit: Some("  "), tab_width: 2, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "debian", unit: None, tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "pug", unit: Some("  "), tab_width: 2, comments: &["//", "//-"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "dunstrc", unit: None, tab_width: 4, comments: &["#", ";"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "rust-format-args", unit: None, tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "rust-format-args-macro", unit: None, tab_width: 4, comments: &[], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (use_list)
  (block)
  (match_block)
  (arguments)
  (parameters)
  (declaration_list)
  (field_declaration_list)
  (field_initializer_list)
  (struct_pattern)
  (tuple_pattern)
  (unit_expression)
  (enum_variant_list)
  (call_expression)
  (binary_expression)
  (field_expression)
  (await_expression)
  (tuple_expression)
  (array_expression)
  (where_clause)
  (type_cast_expression)

  (token_tree)
  (macro_definition)
  (token_tree_pattern)
  (token_repetition)
] @indent

[
  "}"
  "]"
  ")"
] @outdent

; Indent the right side of assignments.
; The #not-same-line? predicate is required to prevent an extra indent for e.g.
; an else-clause where the previous if-clause starts on the same line as the assignment.
(assignment_expression
  .
  (_) @expr-start
  right: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(compound_assignment_expr
  .
  (_) @expr-start
  right: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(let_declaration
  "let" @expr-start
  value: (_) @indent
  alternative: (_)? @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(let_condition
  .
  (_) @expr-start
  value: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(if_expression
  .
  (_) @expr-start
  condition: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(static_item
  .
  (_) @expr-start
  value: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
(field_pattern
  .
  (_) @expr-start
  pattern: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)
; Indent type aliases that span multiple lines, similar to
; regular assignment expressions
(type_item
  .
  (_) @expr-start
  type: (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)

; Some field expressions where the left part is a multiline expression are not
; indented by cargo fmt.
; Because this multiline expression might be nested in an arbitrary number of
; field expressions, this can only be matched using a Regex.
(field_expression
  value: (_) @val
  "." @outdent
  ; Check whether the first line ends with `(`, `{` or `[` (up to whitespace).
  (#match? @val "(\\A[^\\n\\r]+(\\(|\\{|\\[)[\\t ]*(\\n|\\r))")
)
; Same as above, but with an additional `call_expression`. This is required since otherwise
; the arguments of the function call won't be outdented.
(call_expression
  function: (field_expression
    value: (_) @val
    "." @outdent
    (#match? @val "(\\A[^\\n\\r]+(\\(|\\{|\\[)[\\t ]*(\\n|\\r))")
  )
  arguments: (_) @outdent
)


; Indent if guards in patterns.
; Since the tree-sitter grammar doesn't create a node for the if expression,
; it's not possible to do this correctly in all cases. Indenting the tail of the
; whole pattern whenever it contains an `if` only fails if the `if` appears after
; the second line of the pattern (which should only rarely be the case)
(match_pattern
  .
  (_) @expr-start
  "if" @pattern-guard
  (#not-same-line? @expr-start @pattern-guard)
) @indent

; Align closure parameters if they span more than one line
(closure_parameters
  "|"
  .
  (_) @anchor
  (_) @expr-end
  .
  (#not-same-line? @anchor @expr-end)
) @align

(for_expression
  "in" @in
  .
  (_) @indent
  (#not-same-line? @in @indent)
  (#set! "scope" "all")
)
  

"# },
    Lang { key: "clarity", unit: Some("  "), tab_width: 2, comments: &[";;"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "alloy", unit: Some("  "), tab_width: 2, comments: &["//"], blocks: &[("/*", "*/")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
    Lang { key: "luau", unit: Some("  "), tab_width: 2, comments: &["--", "---"], blocks: &[("--[[", "]]"), ("--[=[", "]=]"), ("--[==[", "]==]")], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: r#"[
  (repeat_stmt)
  (for_in_stmt)
  (for_range_stmt)
  (do_stmt)
  (while_stmt)
  (if_stmt)
  ; (else_clause)
  ; (elseif_clause)
  (fn_stmt)
  (local_fn_stmt)
  (anon_fn)
  (bindinglist)
  (varlist)
  (paramlist)
  (paramtypelist)
  (table)
  (cast)
  (tbtype)
  (dyntype)
  (bintype)
  (wraptype)
  (typepack)
  (attribute)
  (parattr)
  (littable)
] @indent

(
  [
    (arglist)
  ] @indent
  (#set! "scope" "all")
)

(
  [
    (explist)
    (interp_exp)
  ] @indent.always
  (#set! "scope" "all")
)

[
  "until"
  "end"
  ")"
  "}"
  "]"
] @outdent

[
  (interp_brace_close)
] @outdent.always

(ret_stmt
  "return" @expr-start
  .
  (_) @indent
  (#not-same-line? @indent @expr-start)
  (#set! "scope" "all")
)

(field
  "[" @expr-start
  .
  field_indexer: (_) @indent
  (#not-same-line? @expr-start @indent)
  (#set! "scope" "all")
)

(_
  (_) @expr-start
  .
  assign_symbol: _ @indent
  .
  (_) @expr-end
  (#not-same-line? @indent @expr-start)
  (#same-line? @expr-end @indent)
  (#set! "scope" "all")
)

(_
  (_) @expr-start
  .
  assign_symbol: _ @assign-sym
  .
  (_) @indent
  (#same-line? @expr-start @assign-sym)
  (#not-same-line? @assign-sym @indent)
  (#set! "scope" "all")
)

(ifexp
  [
    "if"
    "then"
    "elseif"
    "else"
  ] @expr-start
  .
  (_) @indent.always
  (#set! "scope" "all")
  (#not-same-line? @indent.always @expr-start)
)

(fntype
  (paramtypelist) @expr-start
  return_type: (_) @indent
  (#not-same-line? @expr-start @indent)
  (#set! "scope" "all")
)

(exp_wrap
  (_) @expr-content
  (#not-same-line? @indent @expr-content)
  (#not-kind-eq? @expr-content "ifexp")
) @indent

(else_clause
  "else" @outdent
)

(elseif_clause
  "elseif" @outdent
)"# },
    Lang { key: "caddyfile", unit: Some("    "), tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: Some(("caddy", &["fmt", "-"])), indents: r#"[
  (block)
  (matcher_block)
] @indent

((global_options) @indent)

"}" @outdent"# },
    Lang { key: "properties", unit: None, tab_width: 4, comments: &["#"], blocks: &[], pairs: &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')], formatter: None, indents: "" },
];
