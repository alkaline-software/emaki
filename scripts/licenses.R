# The notices of everything the product is made with, in one file the app
# carries and shows (Settings, About, Licenses): licenses.txt in its assets.
# Run after a dependency, a face or a set of icons is added or moved.
#
#   Rscript scripts/licenses.R            write it
#   Rscript scripts/licenses.R --check    stop where it is not what it would write
#
# What is linked in is read from Cargo, over every system it is built for:
# each crate's own license files, and the usual text of its license where its
# package has none. What is no crate (faces, icons, code taken over) is in
# docs/attribution.md and in the license beside it, both of which go in whole.
suppressPackageStartupMessages(library(jsonlite))
root <- normalizePath(file.path(dirname(sub("^--file=", "", grep("^--file=", commandArgs(), value = TRUE)[1])), ".."))
setwd(root)
invisible(Sys.setlocale("LC_COLLATE", "C"))
app <- basename(Sys.glob("crates/*-app"))[1]
name <- sub('^productName = "(.*)"$', "\\1", grep("^productName = ", readLines(file.path("crates", app, "Cargo.toml")), value = TRUE)[1])
out <- file.path("crates", app, "assets/licenses.txt")
check <- "--check" %in% commandArgs(TRUE)
read <- function(f) {
  x <- readChar(f, file.size(f), useBytes = TRUE)
  Encoding(x) <- "UTF-8"
  if (!validUTF8(x)) x <- iconv(x, "latin1", "UTF-8")
  x <- gsub("\r\n?", "\n", x)
  gsub("[ \t]+\n", "\n", gsub("^\\s*\n|\\s+$", "", x))
}

targets <- c("aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc", "x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu")
# A product that carries the toolkit's backend for iPhone and iPad is built for them too.
if (dir.exists("vendor/gpui_ios")) targets <- c(targets, "aarch64-apple-ios")
linked <- list()
for (target in targets) {
  told <- system2("cargo", c("metadata", "--locked", "--format-version", "1", "--filter-platform", target), stdout = TRUE, stderr = FALSE)
  if (!is.null(attr(told, "status"))) stop("cargo metadata failed for ", target)
  m <- fromJSON(paste(told, collapse = ""), simplifyVector = FALSE)
  packages <- setNames(m$packages, vapply(m$packages, `[[`, "", "id"))
  nodes <- setNames(m$resolve$nodes, vapply(m$resolve$nodes, `[[`, "", "id"))
  # What is linked: the plain dependencies, from the app down.
  left <- names(packages)[vapply(packages, function(p) p$name == app, NA)]
  seen <- character()
  while (length(left)) {
    seen <- c(seen, left)
    nexts <- unlist(lapply(nodes[left], function(n) lapply(n$deps, function(d) if (any(vapply(d$dep_kinds, function(k) is.null(k$kind), NA))) d$pkg)))
    left <- setdiff(unique(nexts), seen)
  }
  linked[setdiff(seen, names(linked))] <- packages[setdiff(seen, names(linked))]
}
own <- vapply(linked, function(p) is.null(p$source) && startsWith(p$manifest_path, file.path(root, "crates")), NA)
linked <- linked[!own]

usual <- function(id) {
  f <- file.path("scripts/licenses", paste0(id, ".txt"))
  if (!file.exists(f)) stop("no usual text for ", id, ": add ", f)
  read(f)
}
# The files a package's license is in: its own folder's and those of what it
# has inside, or, from a repository of several crates, the repository's.
named <- "^(licen[sc]e|copying|notice|unlicense|copyright|ofl|ufl)([._-].*)?$|licen[sc]e.*\\.txt$|-(mit|apache|ofl)(\\.txt|\\.md)?$"
files_of <- function(p) {
  dir <- dirname(p$manifest_path)
  all <- list.files(dir, recursive = TRUE)
  all <- all[lengths(strsplit(all, "/")) <= 4 & !grepl("(^|/)(tests?|examples?|benches|fuzz|target|node_modules)/", all)]
  f <- all[grepl(named, basename(all), ignore.case = TRUE) & !grepl("\\.(rs|svg|html|json|toml|js|c|h)$", all, ignore.case = TRUE)]
  f <- file.path(dir, f)
  if (!length(f) && !is.null(p$source) && startsWith(p$source, "git+")) {
    at <- dir
    while (!length(f) && basename(dirname(at)) != "checkouts" && nchar(at) > 1) {
      at <- dirname(at)
      f <- list.files(at, full.names = TRUE)
      f <- f[grepl(named, basename(f), ignore.case = TRUE) & !dir.exists(f)]
    }
  }
  # Offered under several, taken under one: MIT where it is among them.
  says <- if (is.null(p$license)) "" else p$license
  mit <- grepl("mit", basename(f), ignore.case = TRUE) & !grepl("notice", basename(f), ignore.case = TRUE)
  if (grepl("MIT", says) && !grepl("AND", says) && any(mit)) f <- f[mit | grepl("notice", basename(f), ignore.case = TRUE) | dirname(f) != dirname(f[mit][1])]
  # The GPL some C libraries are offered under beside their own is not taken.
  f[!vapply(f, function(x) grepl("^\\s*GNU (LESSER )?GENERAL PUBLIC LICENSE|GNU GENERAL PUBLIC LICENSE\\s+Version", read(x)), NA)]
}
notice <- function(p) {
  f <- files_of(p)
  if (length(f)) return(vapply(f, read, ""))
  says <- p$license
  if (is.null(says)) stop(p$name, " says no license and has no file of one")
  parts <- strsplit(gsub("[()]", "", says), " AND ")[[1]]
  vapply(parts, function(part) {
    any_of <- trimws(strsplit(part, " OR |/| or ")[[1]])
    id <- if ("MIT" %in% any_of) "MIT" else any_of[1]
    who <- unlist(p$authors)
    who <- if (length(who)) paste(trimws(gsub("<[^>]*>", "", who)), collapse = ", ") else paste("the authors of", p$name)
    text <- paste(vapply(strsplit(gsub("\\+$", "", id), " WITH ")[[1]], usual, ""), collapse = "\n\n")
    if (grepl("{who}", text, fixed = TRUE)) sub("{who}", who, text, fixed = TRUE) else text
  }, "")
}

# What a crate holds of others and names nowhere the files above are looked
# for in. The toolkit's own icons are Lucide's. The languages Typst colors in
# a listing are inside two-face, which keeps the licenses of all of them
# packed: how many there are, then a number for the kind, the text and the
# path of each.
held <- function(p) {
  if (p$name == "gpui-component-assets") return(c("its icons (Lucide)" = usual("Lucide")))
  f <- file.path(dirname(p$manifest_path), "generated/acknowledgements_full.bin")
  if (p$name != "two-face") return(character())
  if (!file.exists(f)) stop("two-face keeps the licenses of its languages elsewhere now: read them from there")
  raw <- memDecompress(readBin(f, "raw", file.size(f)), "gzip")
  at <- 0
  number <- function(bytes) { at <<- at + bytes; sum(as.integer(raw[at - bytes + seq_len(bytes)]) * 256^(seq_len(bytes) - 1)) }
  words <- function() { n <- number(8); at <<- at + n; x <- rawToChar(raw[at - n + seq_len(n)]); Encoding(x) <- "UTF-8"; x }
  told <- character()
  while (at < length(raw)) for (i in seq_len(number(8))) { number(4); text <- words(); told[words()] <- gsub("^\\s*\n|\\s+$", "", gsub("\r\n?", "\n", text)) }
  told
}

groups <- list()
for (p in linked[order(vapply(linked, function(p) paste(tolower(p$name), p$version), ""), method = "radix")]) {
  at <- if (!is.null(p$repository)) p$repository else if (!is.null(p$source) && startsWith(p$source, "registry")) paste0("https://crates.io/crates/", p$name) else ""
  if (!is.null(p$license) && grepl("GPL|SSPL|BUSL", p$license) && !grepl("MIT|Apache|BSD", p$license)) stop(p$name, " is under ", p$license)
  line <- trimws(paste0(p$name, " ", p$version, "  ", if (is.null(p$license)) "" else p$license, "  ", at))
  add <- function(line, text) {
    key <- tolower(gsub("[^[:alnum:]]+", " ", text))
    groups[[key]] <<- list(who = unique(c(groups[[key]]$who, line)), text = if (is.null(groups[[key]])) text else groups[[key]]$text)
  }
  for (text in unique(notice(p))) add(line, text)
  inside <- held(p)
  for (path in names(inside)) add(paste0(p$name, " ", p$version, ", ", path), inside[[path]])
}

# What is no crate, by the license beside it.
beside <- sort(system2("git", c("ls-files", "-co", "--exclude-standard", "crates"), stdout = TRUE), method = "radix")
beside <- beside[file.exists(beside)] # one taken away and not yet committed is listed still
beside <- beside[grepl("licen[sc]e|-OFL|-GUST", basename(beside), ignore.case = TRUE) & !grepl("\\.(svg|R|rs)$|/draw/|licenses\\.txt$", beside)]
rule <- strrep("=", 78)
page <- c(name, "", read("LICENSE"), if (file.exists("docs/attribution.md")) c("", rule, "", read("docs/attribution.md")))
for (f in beside) page <- c(page, "", rule, "", sub("^crates/", "", f), "", read(f))
page <- c(page, "", rule, "", paste("The crates linked into", paste0(name, ","), "each with where its source is, and the licenses they come under."))
for (g in groups) page <- c(page, "", rule, "", g$who, "", g$text)
page <- paste0(paste(page, collapse = "\n"), "\n")

if (check) {
  if (!file.exists(out) || !identical(charToRaw(page), readBin(out, "raw", file.size(out)))) stop(out, " is not up to date: Rscript scripts/licenses.R", call. = FALSE)
  cat("licenses: up to date\n")
} else {
  writeBin(charToRaw(enc2utf8(page)), out)
  cat("licenses:", length(linked), "crates,", length(groups), "texts,", length(beside), "beside,", round(file.size(out) / 1e6, 2), "MB\n")
}
