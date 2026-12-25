(fenced_code_block
  (info_string
    (language) @injection.language)
  (code_fence_content) @injection.content)

((html_block) @injection.content (#set! injection.language "html"))

(document . (section . (thematic_break) (_) @injection.content (thematic_break)) (#set! injection.language "yaml"))

((minus_metadata) @injection.content (#set! injection.language "yaml"))

((plus_metadata) @injection.content (#set! injection.language "toml"))

; (Studio.) Each block's inline content by itself, where upstream has them all
; in one combined layer: parsed together, an emphasis opened in one paragraph
; closed in another (a Quarto `{{< include _a.html >}}` and a later `_b.html`),
; which CommonMark never allows.
((inline) @injection.content
  (#set! injection.language "markdown_inline"))
