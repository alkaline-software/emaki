//! The kinds of file there are to open: each a name, the extensions it
//! stands for and the group it is under wherever kinds are listed. What a
//! product's bundle says it opens is written from this table too.

/// A kind of file.
#[derive(Debug, PartialEq, Eq)]
pub struct Kind {
    pub key: &'static str,
    /// What it is called: a format's own name is the same in every
    /// language.
    pub name: &'static str,
    /// The first is the one its row shows and asks the system about; a
    /// change is made for every one.
    pub exts: &'static [&'static str],
    pub group: Group,
    /// Whether it is opened here.
    pub ours: bool,
}

/// What a kind is for, in the order the menu for a new file and Settings
/// have them. Code is what a program is written in; a script is what drives
/// other programs; the web's pages and their dress stand together; what only
/// sets something is configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Office,
    Documents,
    Data,
    Code,
    Scripts,
    Web,
    Config,
}

impl Group {
    pub const ALL: [Group; 7] = [Group::Office, Group::Documents, Group::Data, Group::Code, Group::Scripts, Group::Web, Group::Config];

    pub fn key(self) -> &'static str {
        match self {
            Group::Office => "office",
            Group::Documents => "documents",
            Group::Data => "data",
            Group::Code => "code",
            Group::Scripts => "scripts",
            Group::Web => "web",
            Group::Config => "config",
        }
    }
}

const fn kind(group: Group, key: &'static str, name: &'static str, exts: &'static [&'static str]) -> Kind {
    Kind { key, name, exts, group, ours: true }
}

/// One that is not opened here, whose app can be chosen here all the same.
const fn other(group: Group, key: &'static str, name: &'static str, exts: &'static [&'static str]) -> Kind {
    Kind { key, name, exts, group, ours: false }
}

pub const KINDS: &[Kind] = &[
    kind(Group::Documents, "markdown", "Markdown", &["md", "markdown", "mdown", "mkd"]),
    kind(Group::Documents, "quarto", "Quarto", &["qmd"]),
    kind(Group::Documents, "rmarkdown", "R Markdown", &["rmd"]),
    kind(Group::Documents, "plain", "Plain Text", &["txt", "text", "log"]),
    kind(Group::Documents, "latex", "LaTeX", &["tex", "sty", "cls"]),
    kind(Group::Documents, "bibtex", "BibTeX", &["bib"]),
    kind(Group::Documents, "typst", "Typst", &["typ"]),
    kind(Group::Office, "word", "Word", &["docx", "docm", "dotx", "dotm"]),
    kind(Group::Office, "word-97", "Word 97–2003", &["doc", "dot"]),
    kind(Group::Office, "rtf", "Rich Text", &["rtf"]),
    kind(Group::Office, "odt", "OpenDocument Text", &["odt"]),
    kind(Group::Office, "ods", "OpenDocument Spreadsheet", &["ods"]),
    kind(Group::Documents, "pdf", "PDF", &["pdf"]),
    kind(Group::Office, "powerpoint", "PowerPoint", &["pptx", "pptm", "ppsx", "ppsm", "potx", "potm"]),
    kind(Group::Office, "powerpoint-97", "PowerPoint 97–2003", &["ppt", "pps", "pot"]),
    kind(Group::Office, "excel", "Excel", &["xlsx", "xlsm", "xlsb", "xltx", "xltm"]),
    kind(Group::Office, "excel-97", "Excel 97–2003", &["xls", "xlt"]),
    kind(Group::Web, "html", "HTML", &["html", "htm"]),
    other(Group::Documents, "epub", "EPUB", &["epub"]),
    kind(Group::Code, "r", "R", &["r"]),
    kind(Group::Code, "python", "Python", &["py", "pyi"]),
    kind(Group::Code, "notebook", "Jupyter", &["ipynb"]),
    kind(Group::Code, "javascript", "JavaScript", &["js", "mjs", "cjs", "jsx"]),
    kind(Group::Code, "typescript", "TypeScript", &["ts", "mts", "cts", "tsx"]),
    kind(Group::Web, "css", "CSS", &["css"]),
    kind(Group::Web, "scss", "SCSS", &["scss", "sass"]),
    kind(Group::Web, "less", "Less", &["less"]),
    kind(Group::Code, "c", "C", &["c", "h"]),
    kind(Group::Code, "cpp", "C++", &["cpp", "cc", "cxx", "hpp", "hh", "hxx"]),
    kind(Group::Code, "csharp", "C#", &["cs"]),
    kind(Group::Code, "rust", "Rust", &["rs"]),
    kind(Group::Code, "go", "Go", &["go"]),
    kind(Group::Code, "swift", "Swift", &["swift"]),
    kind(Group::Code, "java", "Java", &["java"]),
    kind(Group::Code, "kotlin", "Kotlin", &["kt", "kts"]),
    kind(Group::Code, "ruby", "Ruby", &["rb"]),
    kind(Group::Code, "php", "PHP", &["php"]),
    kind(Group::Code, "lua", "Lua", &["lua"]),
    kind(Group::Code, "julia", "Julia", &["jl"]),
    kind(Group::Code, "haskell", "Haskell", &["hs"]),
    kind(Group::Code, "ocaml", "OCaml", &["ml", "mli"]),
    kind(Group::Code, "dart", "Dart", &["dart"]),
    kind(Group::Config, "nix", "Nix", &["nix"]),
    kind(Group::Code, "perl", "Perl", &["pl", "pm"]),
    kind(Group::Scripts, "powershell", "PowerShell", &["ps1", "psm1", "psd1"]),
    kind(Group::Code, "matlab", "MATLAB", &["m"]),
    kind(Group::Code, "fortran", "Fortran", &["f90", "f95", "f03", "f08", "f", "for"]),
    kind(Group::Code, "objc", "Objective-C++", &["mm"]),
    kind(Group::Config, "terraform", "Terraform", &["tf", "tfvars", "hcl"]),
    kind(Group::Scripts, "sql", "SQL", &["sql"]),
    kind(Group::Scripts, "shell", "Shell", &["sh", "bash", "zsh", "fish"]),
    kind(Group::Data, "csv", "CSV", &["csv"]),
    kind(Group::Data, "tsv", "TSV", &["tsv", "tab"]),
    kind(Group::Data, "json", "JSON", &["json", "jsonl"]),
    kind(Group::Config, "yaml", "YAML", &["yaml", "yml"]),
    kind(Group::Config, "toml", "TOML", &["toml"]),
    kind(Group::Data, "xml", "XML", &["xml"]),
    kind(Group::Config, "ini", "INI", &["ini", "cfg", "conf"]),
    kind(Group::Data, "parquet", "Parquet", &["parquet"]),
];

/// The pictures, videos and sounds, by extension. These
/// apps are for what is written: they show these where a file holds them and
/// open none as a file of its own. An SVG is written too, and opens as its text.
const MEDIA: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "ico", "icns", "pbm", "pgm", "ppm", "pnm", "heic", "heif", "avif", "jxl", "jp2", "psd", "tga", "exr", "hdr", "dng", "cr2", "cr3", "nef", "arw", "raf", "orf", "rw2", "jfif", "jxr", "dds", "cur", "kra", "psb", //
    "mp4", "m4v", "mov", "webm", "ogv", "mkv", "avi", "mpg", "mpeg", "wmv", "flv", "3gp", "m2v", "mpe", "rmvb", "vob", //
    "mp3", "wav", "m4a", "aac", "flac", "ogg", "oga", "opus", "aif", "aiff", "wma", "mid", "midi",
];

/// What is neither written nor shown here: archives, programs, databases,
/// fonts, other apps' own documents.
const CLOSED: &[&str] = &[
    "zip", "tar", "gz", "tgz", "bz2", "xz", "zst", "7z", "rar", "dmg", "pkg", "iso", "img", "deb", "rpm", "apk", "ipa", "msi", "cab", //
    "exe", "dll", "so", "dylib", "o", "a", "obj", "lib", "class", "jar", "war", "wasm", "pyc", "pyo", "node", "rlib", "rmeta", //
    "db", "sqlite", "sqlite3", "mdb", "accdb", "rds", "rda", "rdata", "feather", "arrow", "h5", "hdf5", "npy", "npz", "sav", "dta", "xpt", //
    "ttf", "otf", "ttc", "woff", "woff2", "eot", //
    "odp", "odg", "ott", "ots", "otp", "ppam", "xlam", "xla", //
    "bin", "gguf", "onnx", "pth", "ckpt", "safetensors", "joblib", "pickle", "pyd", "mat", "avro", "orc", "duckdb", "db3", "gpkg", "sas7bdat", "pfx", "p12", "dex", "nupkg", "vsix", "msix", "flatpak", "appimage", "tbz", "tbz2", "kmz", "glb", "fbx", "aep", //
    "epub", "mobi", "azw3", "pages", "numbers", "sketch", "xd", "ai", "indd", "blend", "xcf", "afdesign", "afphoto",
];

/// Whether a file is a picture, a video or a sound, by its name.
pub fn is_media(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| MEDIA.contains(&e.to_ascii_lowercase().as_str()))
}

/// Whether files of an extension are opened (lowercase). One never
/// heard of may be text, and is opened.
pub fn opens(ext: &str) -> bool {
    !MEDIA.contains(&ext) && !CLOSED.contains(&ext)
}

/// The same by a file's name: what a panel for opening files lets be chosen.
pub fn opens_name(name: &str) -> bool {
    std::path::Path::new(name).extension().is_none_or(|e| opens(&e.to_string_lossy().to_ascii_lowercase()))
}

/// Every extension that is not opened.
pub fn closed() -> impl Iterator<Item = &'static str> {
    MEDIA.iter().chain(CLOSED).copied()
}

pub fn of(group: Group) -> impl Iterator<Item = &'static Kind> {
    KINDS.iter().filter(move |k| k.group == group)
}

/// A type of file a new one is begun as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Type {
    pub name: &'static str,
    /// What the file is called: `*.py`, or all of its name (`Makefile`).
    pub file: String,
    /// Every extension it has, the first the one it is begun with.
    pub exts: Vec<&'static str>,
}

impl Type {
    /// What is shown beside its name: what its file is called, or ends in,
    /// and its other extensions.
    pub fn shown(&self) -> String {
        let first = self.file.trim_start_matches('*');
        let rest = self.exts.iter().map(|e| format!(".{e}")).filter(|e| !e.eq_ignore_ascii_case(first));
        std::iter::once(first.to_string()).chain(rest).collect::<Vec<_>>().join(" ")
    }
}

/// Languages known by their files that no kind above has: what Settings
/// does not list, the system having no app for them.
const MORE: &[(Group, &str, &[&str])] = &[
    (Group::Code, "Elixir", &["ex", "exs"]),
    (Group::Code, "Scala", &["scala"]),
    (Group::Code, "Zig", &["zig"]),
    (Group::Data, "GraphQL", &["graphql", "gql"]),
    (Group::Data, "Protocol Buffers", &["proto"]),
    (Group::Data, "SVG", &["svg"]),
    (Group::Documents, "Diff", &["diff", "patch"]),
    (Group::Documents, "Graphviz", &["gv"]),
    (Group::Scripts, "CMake", &["cmake"]),
    (Group::Scripts, "Vim Script", &["vim"]),
    (Group::Web, "Astro", &["astro"]),
    (Group::Web, "Handlebars", &["hbs", "handlebars"]),
    (Group::Web, "Jinja", &["jinja", "jinja2", "j2"]),
    (Group::Web, "Svelte", &["svelte"]),
];

/// Those known by the whole of their names.
const NAMED: &[(Group, &str, &str)] = &[(Group::Scripts, "Docker", "Dockerfile"), (Group::Scripts, "Make", "Makefile")];

/// What a fetched language is called here, where its own name is only what
/// its file is called: a type has a name and a file, and shows both.
const CALLED: &[(&str, &str)] = &[("caddyfile", "Caddy"), ("earthfile", "Earthly"), ("env", "Environment"), ("bitbake", "BitBake"), ("nasm", "Assembly"), ("nestedtext", "NestedText"), ("pkgbuild", "Arch Linux Package"), ("todotxt", "Todo.txt"), ("yara", "YARA")];

/// The whole name a language's file is begun with, where it is known by
/// that more than by an extension, or where the first of its names is a
/// rare one.
const WHOLE: &[(&str, &str)] = &[("blade", "*.blade.php"), ("git-config", ".gitconfig"), ("git-ignore", ".gitignore"), ("just", "justfile"), ("snakemake", "Snakefile")];

/// A kind whose extension is written with a capital, though it is known by
/// it either way.
const CAPITAL: &[(&str, &str)] = &[("r", "R"), ("rmd", "Rmd")];

/// An extension as it is written on a file.
pub fn written(ext: &'static str) -> &'static str {
    CAPITAL.iter().find(|c| c.0 == ext).map_or(ext, |c| c.1)
}

/// The languages fetched as they are met that are something other than code,
/// and those that are nobody's to begin (what a program writes for itself,
/// or a part of another file).
const FETCHED: &[(Group, &[&str])] = &[
    (Group::Documents, &["bibtex", "djot", "gemini", "ledger", "beancount", "log", "mail", "markdoc", "mermaid", "org", "pod", "po", "rst", "todotxt", "xit", "edoc", "ink", "dot"]),
    (Group::Data, &["json-ld", "json5", "textproto", "thrift", "capnp", "dbml", "dtd", "prisma", "esdl", "fidl", "smithy", "typespec", "ldif", "nestedtext", "ron", "pem", "haskell-persistent"]),
    (Group::Scripts, &["awk", "fish", "elvish", "just", "earthfile", "gn", "gpr", "jq", "ld", "meson", "msbuild", "pkgbuild", "prql", "robot", "snakemake", "starlark", "task", "tcl", "vhs", "werk", "hurl", "gherkin", "dune", "bitbake", "regex", "tablegen", "yara", "docker-compose", "cylc"]),
    (Group::Web, &["blade", "eex", "heex", "gjs", "gts", "pug", "templ", "tera", "twig", "vento", "vue", "webc"]),
    (Group::Config, &["bicep", "caddyfile", "cel", "cpon", "cue", "devicetree", "dhall", "env", "fga", "git-attributes", "git-config", "git-ignore", "godot-resource", "gomod", "gowork", "jsonnet", "kdl", "nickel", "pkl", "properties", "rego", "spicedb", "systemd", "tfvars", "yuck"]),
];
const NOT_BEGUN: &[&str] = &["git-rebase", "passwd", "hosts", "strace", "lpf", "t32", "debian", "tsq", "dunstrc", "ghostty", "jjdescription", "xtc", "iex"];

/// The extension a fetched language's file is begun with, where the first
/// of its list is a rare one.
const USUAL: &[(&str, &str)] = &[
    ("beancount", "beancount"),
    ("clojure", "clj"),
    ("common-lisp", "lisp"),
    ("cpon", "cpon"),
    ("devicetree", "dts"),
    ("erlang", "erl"),
    ("forth", "fth"),
    ("fsharp", "fs"),
    ("glsl", "glsl"),
    ("godot-resource", "tres"),
    ("ledger", "ledger"),
    ("mermaid", "mmd"),
    ("nasm", "asm"),
    ("pascal", "pas"),
    ("pem", "pem"),
    ("pkl", "pkl"),
    ("properties", "properties"),
    ("robot", "robot"),
    ("scheme", "scm"),
    ("sourcepawn", "sp"),
    ("starlark", "bzl"),
    ("supercollider", "scd"),
    ("systemd", "service"),
    ("textproto", "textproto"),
    ("todotxt", "todotxt"),
    ("verilog", "sv"),
    ("vhdl", "vhdl"),
];

/// Every type of file in a group, by name. Office's are the app's to say:
/// which of them it writes is its engines'.
pub fn types(group: Group) -> Vec<Type> {
    let mut out: Vec<Type> = Vec::new();
    let had: std::collections::HashSet<&'static str> = KINDS.iter().flat_map(|k| k.exts).chain(MORE.iter().flat_map(|m| m.2)).copied().collect();
    out.extend(of(group).filter(|k| k.ours && k.key != "pdf").map(|k| Type { name: k.name, file: format!("*.{}", written(k.exts[0])), exts: k.exts.to_vec() }));
    out.extend(MORE.iter().filter(|m| m.0 == group).map(|m| Type { name: m.1, file: format!("*.{}", m.2[0]), exts: m.2.to_vec() }));
    out.extend(NAMED.iter().filter(|m| m.0 == group).map(|m| Type { name: m.1, file: m.2.into(), exts: Vec::new() }));
    for g in crate::grammar_packs::GRAMMARS.iter().filter(|g| !NOT_BEGUN.contains(&g.key)) {
        let mut exts: Vec<&'static str> = g.extensions.iter().copied().filter(|e| e.is_ascii() && !had.contains(e) && opens(e)).collect();
        // One that two languages share is with the one its files are read as.
        exts.retain(|e| crate::grammars::for_path(&format!("a.{e}")).is_some_and(|f| f.key == g.key));
        // One listed above has its rarer extensions left (LaTeX's `.bbx`): it
        // is not listed again for them.
        if KINDS.iter().any(|k| k.name == g.name) || MORE.iter().any(|m| m.1 == g.name) {
            continue;
        }
        let is = FETCHED.iter().find(|(_, keys)| keys.contains(&g.key)).map_or(Group::Code, |f| f.0);
        if is != group {
            continue;
        }
        if let Some(at) = USUAL.iter().find(|u| u.0 == g.key).and_then(|u| exts.iter().position(|e| *e == u.1)) {
            exts[..=at].rotate_right(1);
        }
        let whole = g.globs.iter().find(|n| !n.contains(['*', '/', '{']));
        let file = match (exts.first(), whole) {
            _ if WHOLE.iter().any(|w| w.0 == g.key) => WHOLE.iter().find(|w| w.0 == g.key).unwrap().1.to_string(),
            (Some(e), _) => format!("*.{e}"),
            (None, Some(n)) => n.to_string(),
            _ => continue,
        };
        out.push(Type { name: CALLED.iter().find(|c| c.0 == g.key).map_or(g.name, |c| c.1), file, exts });
    }
    out.sort_by_cached_key(|t| (t.name.to_lowercase(), t.file.clone()));
    out
}

/// Extensions that are folders to a Mac, whatever they are elsewhere (an
/// Erlang app's `.app`): no file of ours, and nothing to claim.
const FOLDERS: &[&str] = &["app", "service"];

/// Every kind that is opened with its extensions, each extension once: what the
/// Mac's bundle claims, with an icon for each. A name that is whole
/// (`Makefile`) has none, since the system goes by the extension alone.
pub fn claimed() -> Vec<(&'static str, Vec<&'static str>)> {
    let mut had = std::collections::HashSet::new();
    let kinds = KINDS.iter().filter(|k| k.ours).map(|k| (k.name, k.exts.to_vec()));
    let all = kinds.chain(Group::ALL.into_iter().flat_map(types).map(|t| (t.name, t.exts)));
    all.map(|(name, exts)| (name, exts.into_iter().filter(|e| !e.contains('.') && !FOLDERS.contains(e) && had.insert(*e)).collect::<Vec<_>>())).filter(|k| !k.1.is_empty()).collect()
}

pub fn named(key: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A type is listed once, in one group.
    #[test]
    fn no_type_is_listed_twice() {
        let mut had = std::collections::HashSet::new();
        for t in Group::ALL.into_iter().flat_map(types) {
            assert!(had.insert(t.name), "{}", t.name);
        }
    }

    /// A type has a name, and beside it what its file is called: neither
    /// stands for the other.
    #[test]
    fn a_type_has_a_name_and_a_file() {
        for t in Group::ALL.into_iter().flat_map(types) {
            assert!(!t.name.starts_with('.') && t.name != t.file && !t.shown().is_empty(), "{} is only what its file is called", t.name);
        }
        let shown = |name: &str| Group::ALL.into_iter().flat_map(types).find(|t| t.name == name).map(|t| t.shown());
        for (name, is) in [("Docker", "Dockerfile"), ("Environment", ".env"), ("Git Ignore", ".gitignore"), ("Git Config", ".gitconfig"), ("Just", "justfile .just"), ("R", ".R"), ("Pkl", ".pkl .pcf")] {
            assert_eq!(shown(name).as_deref(), Some(is), "{name}");
        }
    }

    /// No picture, video or sound is opened, nor an archive or a
    /// program; whatever is listed, or colored as a language, is.
    #[test]
    fn what_is_not_written_is_not_opened() {
        for name in ["a.png", "b.HEIC", "c.mp4", "d.flac", "e.zip", "f.dmg", "g.sqlite", "h.woff2"] {
            assert!(!opens_name(name), "{name}");
        }
        for name in ["a.svg", "b", "Makefile", ".env", "c.zzz", "d.parquet", "e.key"] {
            assert!(opens_name(name), "{name}");
        }
        for k in KINDS {
            for e in k.exts {
                assert_eq!(opens(e), k.ours, "{e}");
            }
        }
        for e in closed() {
            assert!(crate::files::lang_for_path(&format!("x.{e}")).is_empty() || e == "o" || e == "a", "{e} is a language's");
        }
    }

    /// Every type stands in one group, under a name of its own, and its file
    /// is one there is a language for.
    #[test]
    fn every_type_is_listed_once() {
        let mut files = std::collections::HashSet::new();
        for g in Group::ALL {
            let types = types(g);
            assert!(types.len() >= 5, "{g:?}");
            for t in types {
                assert!(files.insert(t.file.clone()), "{} twice", t.file);
                let name = t.file.replace('*', "a");
                assert!(KINDS.iter().any(|k| k.exts.contains(&t.exts.first().copied().unwrap_or("-"))) || !crate::files::lang_for_path(&name).is_empty(), "{name} is no language");
            }
        }
        for (_, keys) in FETCHED {
            for key in *keys {
                assert!(crate::grammars::named(key).is_some(), "{key}");
            }
        }
        for key in NOT_BEGUN.iter().chain(USUAL.iter().chain(CALLED).chain(WHOLE).map(|(k, _)| k)) {
            assert!(crate::grammars::named(key).is_some(), "{key}");
        }
    }

    #[test]
    fn an_extension_is_one_kinds() {
        let mut seen = std::collections::HashSet::new();
        for e in KINDS.iter().flat_map(|k| k.exts).chain(MORE.iter().flat_map(|m| m.2)) {
            assert!(seen.insert(*e), "{e} is in two kinds");
            assert_eq!(*e, e.to_ascii_lowercase());
        }
    }
}
