//! What the window reads out of a text file besides its words: a table's
//! cells and where each is written, a YAML header's fields, a notebook's
//! cells as markdown, and the language a file is in by its name.

use std::path::Path;

/// What a cell holds, from how it is written: the quotes around it
/// taken off and a doubled quote made one.
pub fn cell_value(written: &str) -> String {
    match written.strip_prefix('"') {
        Some(rest) => rest.strip_suffix('"').unwrap_or(rest).replace("\"\"", "\""),
        None => written.to_string(),
    }
}

/// How a cell holding `value` is written: in quotes when it must be
/// (the separator, a quote, a line break, a space at either end) or
/// when `quoted` says the cell was in quotes before, as it is otherwise.
pub fn cell_written(value: &str, sep: char, quoted: bool) -> String {
    let must = value.contains(sep) || value.contains(['"', '\n', '\r']) || value.starts_with(' ') || value.ends_with(' ');
    if quoted || must { format!("\"{}\"", value.replace('"', "\"\"")) } else { value.to_string() }
}

/// The YAML header a markdown file opens with, as a field a line, and
/// the text under it. A field is a key at the left edge and what it
/// holds as it reads: a folded or quoted value as its words, a list as an
/// item a line, anything nested as it is written. `None` when the file
/// does not open with one: no closing line, or a line at the left edge
/// that is no key, which is a rule over a paragraph and not a header.
pub fn front_matter(text: &str) -> Option<(Vec<(String, String)>, &str)> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let first = body.split_inclusive('\n').next()?;
    if first.trim_end() != "---" || !first.ends_with('\n') {
        return None;
    }
    let mut at = first.len();
    let mut lines: Vec<&str> = Vec::new();
    let rest = loop {
        let line = body[at..].split_inclusive('\n').next()?;
        at += line.len();
        let bare = line.trim_end();
        if bare == "---" || bare == "..." {
            break &body[at..];
        }
        lines.push(line.trim_end_matches(['\n', '\r']));
    };
    let mut fields: Vec<(String, Vec<&str>)> = Vec::new();
    for line in lines {
        let nested = line.starts_with([' ', '\t']) || line.starts_with("- ") || line == "-";
        if line.trim().is_empty() || nested {
            if let Some((_, more)) = fields.last_mut() {
                more.push(line);
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once(':')?;
        if key.is_empty() || !(value.is_empty() || value.starts_with(' ')) {
            return None;
        }
        fields.push((key.trim().trim_matches(['"', '\'']).to_string(), vec![value.trim()]));
    }
    if fields.is_empty() {
        return None;
    }
    let unquote = |v: &str| -> String {
        let v = v.trim();
        for q in ['"', '\''] {
            if v.len() >= 2 && v.starts_with(q) && v.ends_with(q) {
                return v[1..v.len() - 1].to_string();
            }
        }
        v.to_string()
    };
    let fields = fields
        .into_iter()
        .map(|(key, lines)| {
            let head = lines[0];
            let mut more: Vec<&str> = lines[1..].to_vec();
            while more.last().is_some_and(|l| l.trim().is_empty()) {
                more.pop();
            }
            let indent = more.iter().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
            let dedent = |l: &str| l.get(indent..).unwrap_or("").to_string();
            let value = if head.starts_with('>') || head.starts_with('|') {
                // A block: folded into one line of words, or kept as its lines.
                let lines: Vec<String> = more.iter().map(|l| dedent(l)).collect();
                if head.starts_with('>') {
                    lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
                } else {
                    lines.join("\n")
                }
            } else if head.is_empty() {
                // A list of plain things reads as an item a line.
                let plain = more.iter().all(|l| {
                    let l = dedent(l);
                    l.trim().is_empty() || (l.starts_with("- ") && !l[2..].contains(": "))
                });
                more.iter().map(|l| dedent(l)).filter(|l| !plain || !l.trim().is_empty()).map(|l| if plain { unquote(&l[2..]) } else { l }).collect::<Vec<_>>().join("\n")
            } else if more.is_empty() && head.starts_with('[') && head.ends_with(']') {
                head[1..head.len() - 1].split(',').map(|v| unquote(v)).filter(|v| !v.is_empty()).collect::<Vec<_>>().join(", ")
            } else {
                // A plain value may run on over indented lines.
                let mut words = vec![head.to_string()];
                words.extend(more.iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()));
                unquote(&words.join(" "))
            };
            (key, value)
        })
        .collect();
    Some((fields, rest))
}

/// A header's fields as a markdown table, a field a row, for the view
/// that draws the text under it: one text, so one selection runs through
/// both. A table's first row is its head, and here that is the first
/// field. What a value holds is written so that markdown reads none of
/// it as its own marks.
pub fn front_matter_table(fields: &[(String, String)]) -> String {
    let cell = |text: &str| -> String {
        let mut out = String::new();
        for (ix, line) in text.lines().enumerate() {
            if ix > 0 {
                out.push_str("<br>");
            }
            // An indent is kept by spaces markdown does not fold away.
            let lead = line.len() - line.trim_start_matches(' ').len();
            out.push_str(&"\u{a0}".repeat(lead));
            for c in line[lead..].chars() {
                if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|' | '~' | '&' | '#' | '$') {
                    out.push('\\');
                }
                out.push(c);
            }
        }
        out
    };
    let mut out = String::new();
    for (ix, (key, value)) in fields.iter().enumerate() {
        out.push_str(&format!("| {} | {} |\n", cell(key), cell(value)));
        if ix == 0 {
            out.push_str("|---|---|\n");
        }
    }
    out
}

/// A Jupyter notebook as markdown, to read: each markdown cell as it
/// is, each code cell fenced in the notebook's language with `In [n]`
/// over it, and what it printed fenced under it. A picture among the
/// outputs is a line saying so. `None` when the text is no notebook.
pub fn notebook_markdown(text: &str) -> Option<String> {
    notebook_with(text, &|_| "*A picture. Open the notebook to see it.*".into())
}

/// The same, each picture among the outputs written as `picture` has it from
/// what the notebook holds of it, by its kinds (`image/png`).
pub fn notebook_with(text: &str, picture: &dyn Fn(&serde_json::Map<String, serde_json::Value>) -> String) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let cells = v.get("cells")?.as_array()?;
    let lang = v.pointer("/metadata/kernelspec/language").or_else(|| v.pointer("/metadata/language_info/name")).and_then(|l| l.as_str()).unwrap_or("python").to_lowercase();
    // A cell's `source` and an output's `text` are a string or its lines.
    let joined = |v: Option<&serde_json::Value>| match v {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Array(lines)) => lines.iter().filter_map(|l| l.as_str()).collect(),
        _ => String::new(),
    };
    // A fence longer than any run of backticks in what it holds.
    let fenced = |body: &str, lang: &str| {
        let mut longest = 0;
        let mut run = 0;
        for c in body.chars() {
            run = if c == '`' { run + 1 } else { 0 };
            longest = longest.max(run);
        }
        let fence = "`".repeat(longest.max(2) + 1);
        format!("{fence}{lang}\n{}\n{fence}\n\n", body.trim_end_matches('\n'))
    };
    let mut out = String::new();
    for cell in cells {
        let source = joined(cell.get("source"));
        match cell.get("cell_type").and_then(|t| t.as_str()) {
            Some("markdown") => {
                out.push_str(source.trim_end());
                out.push_str("\n\n");
            }
            Some("code") => {
                let n = cell.get("execution_count").and_then(|n| n.as_u64()).map(|n| n.to_string()).unwrap_or_else(|| " ".into());
                out.push_str(&format!("**In [{n}]**\n\n"));
                out.push_str(&fenced(&source, &lang));
                for output in cell.get("outputs").and_then(|o| o.as_array()).into_iter().flatten() {
                    let data = output.get("data");
                    let words = match output.get("output_type").and_then(|t| t.as_str()) {
                        Some("stream") => joined(output.get("text")),
                        Some("error") => format!("{}: {}", output.get("ename").and_then(|e| e.as_str()).unwrap_or("error"), output.get("evalue").and_then(|e| e.as_str()).unwrap_or("")),
                        _ => joined(data.and_then(|d| d.get("text/plain"))),
                    };
                    if let Some(held) = data.and_then(|d| d.as_object()).filter(|d| d.keys().any(|k| k.starts_with("image/"))) {
                        out.push_str(&picture(held));
                        out.push_str("\n\n");
                    } else if !words.trim().is_empty() {
                        out.push_str(&fenced(&words, "text"));
                    }
                }
            }
            _ if !source.trim().is_empty() => out.push_str(&fenced(&source, "text")),
            _ => {}
        }
    }
    Some(out)
}

pub fn fence_for(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    "`".repeat((longest + 1).max(3))
}

pub fn lang_for_path(path: &str) -> &'static str {
    let name = Path::new(path).file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    // A file known by its whole name.
    match name.as_str() {
        "makefile" | "gnumakefile" => return "make",
        "dockerfile" | "containerfile" => return "dockerfile",
        "cmakelists.txt" => return "cmake",
        ".bashrc" | ".bash_profile" | ".bash_aliases" | ".bash_login" | ".bash_logout" | ".zshrc" | ".zprofile" | ".zshenv" | ".zlogin" | ".zlogout" | ".profile" | ".kshrc" | ".xinitrc" => return "bash",
        ".rprofile" | ".rhistory" => return "r",
        ".renviron" => return "env",
        ".vimrc" | ".gvimrc" | ".exrc" => return "vim",
        "gemfile" | "rakefile" | "podfile" | "brewfile" | "fastfile" | "appfile" | "vagrantfile" | "guardfile" | "capfile" | "dangerfile" => return "ruby",
        "cargo.lock" | "poetry.lock" | "uv.lock" | "pipfile" => return "toml",
        ".prettierrc" | ".eslintrc" | ".babelrc" | ".swcrc" | "composer.lock" | "pipfile.lock" | "bun.lock" | "deno.lock" | "flake.lock" | "renv.lock" => return "json",
        ".clang-format" | ".clang-tidy" | ".clangd" | ".condarc" => return "yaml",
        ".editorconfig" | ".npmrc" | ".yarnrc" => return "ini",
        "makefile.am" | "makefile.in" => return "make",
        _ => {}
    }
    // An R package's two, which are written this way and no other.
    match Path::new(path).file_name().and_then(|n| n.to_str()) {
        Some("DESCRIPTION") => return "debian",
        Some("NAMESPACE") => return "r",
        _ => {}
    }
    if name.starts_with("dockerfile.") || name.ends_with(".dockerfile") {
        return "dockerfile";
    }
    if name.ends_with(".blade.php") {
        return "blade";
    }
    let ext = Path::new(path).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "py" | "pyi" | "pyw" | "pyx" | "pxd" => "python",
        "r" => "r",
        "js" | "mjs" | "cjs" => "javascript",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "jsx" => "jsx",
        "json" | "jsonl" | "ndjson" | "jsonc" | "geojson" | "topojson" | "webmanifest" | "har" | "map" | "arb" | "code-workspace" | "code-snippets" => "json",
        "sh" | "zsh" | "bash" | "ksh" | "command" => "bash",
        "yml" | "yaml" | "cff" => "yaml",
        "toml" => "toml",
        "md" | "markdown" | "mdown" | "mkd" | "qmd" | "rmd" => "markdown",
        "html" | "htm" | "xhtml" => "html",
        "xml" | "svg" | "plist" | "xsl" | "xslt" | "rss" | "atom" | "xsd" | "csproj" | "fsproj" | "vcxproj" | "xaml" | "axaml" | "resx" | "storyboard" | "xib" | "entitlements" | "kml" | "gpx" | "opml" | "wsdl" | "xlf" | "xliff" | "csl" | "qrc" | "ui" => "xml",
        "css" => "css",
        "scss" | "sass" | "less" => "scss",
        "sql" | "psql" | "pgsql" | "mysql" => "sql",
        "go" => "go",
        "rs" => "rust",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" | "h++" | "c++" | "ipp" | "tpp" | "ino" | "cu" | "cuh" | "metal" => "cpp",
        "cs" => "csharp",
        "kt" | "kts" => "kotlin",
        "php" => "php",
        "zig" => "zig",
        "scala" | "sbt" => "scala",
        "ex" | "exs" => "elixir",
        "proto" => "proto",
        "graphql" | "gql" => "graphql",
        "cmake" => "cmake",
        "mk" => "make",
        "diff" | "patch" => "diff",
        "svelte" => "svelte",
        "astro" => "astro",
        "java" => "java",
        "rb" | "gemspec" | "podspec" | "rake" | "ru" => "ruby",
        "swift" => "swift",
        "lua" => "lua",
        "vim" => "vim",
        "jl" => "julia",
        "hs" => "haskell",
        "dart" => "dart",
        "nix" => "nix",
        "ml" => "ocaml",
        "pl" | "pm" => "perl",
        "ps1" | "psm1" | "psd1" => "powershell",
        // An `.m` file is MATLAB's far more often than Objective-C's,
        // whose `.mm` is its own.
        "m" => "matlab",
        "mm" => "objc",
        "ini" | "cfg" | "conf" | "cnf" | "desktop" | "reg" | "inf" => "ini",
        "tf" | "tfvars" | "hcl" => "hcl",
        "f90" | "f95" | "f03" | "f08" | "f77" | "f" | "for" => "fortran",
        "ltx" | "rnw" => "latex",
        "gv" => "dot",
        "ada" => "ada",
        "dpr" => "pascal",
        "rproj" => "debian",
        "leex" => "eex",
        "env" => "env",
        "jinja" | "jinja2" | "j2" | "njk" => "htmldjango",
        "hbs" | "handlebars" => "glimmer",
        _ => crate::grammars::for_path(path).map_or("", |g| g.key),
    }
}

/// A file's name as Finder orders it by name: letters without regard
/// to case, a run of digits by its number, so "shot 2" comes before
/// "shot 10". Names equal that way fall back on the name as written.
pub fn name_order(name: &str) -> (Vec<(u64, String)>, String) {
    let mut out: Vec<(u64, String)> = Vec::new();
    let mut was_digit = None;
    for c in name.chars() {
        let digit = c.is_ascii_digit();
        if was_digit != Some(digit) {
            out.push((0, String::new()));
            was_digit = Some(digit);
        }
        let Some(last) = out.last_mut() else { continue };
        match c.to_digit(10).filter(|_| digit) {
            Some(d) => last.0 = last.0.saturating_mul(10).saturating_add(d as u64),
            None => last.1.extend(c.to_lowercase()),
        }
    }
    (out, name.to_string())
}
