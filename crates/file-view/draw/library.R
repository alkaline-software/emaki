# The icons a person puts in a document (src/parts/icons.rs), from Kubai's package:
#   npm pack kubai-icons-static@0.31.1, unpacked outside the repository
#   Rscript crates/file-view/draw/library.R <the unpacked package>
# A line an icon: its name, its group, its other names, its body drawn in lines and,
# where there is one, filled in. One that needs a mask is left out: Office draws none.
pkg <- commandArgs(TRUE)[1]
here <- dirname(sub("^--file=", "", grep("^--file=", commandArgs(FALSE), value = TRUE)))
read <- function(name) jsonlite::fromJSON(file.path(pkg, name), simplifyVector = FALSE)
body <- function(style, name) {
  path <- file.path(pkg, style, paste0(name, ".svg"))
  if (!file.exists(path)) return("")
  svg <- paste(readLines(path, warn = FALSE), collapse = "")
  if (grepl("<mask|<filter|<clipPath|<image", svg)) return("")
  svg <- sub("^<svg[^>]*>", "", svg)
  svg <- sub("</svg>\\s*$", "", svg)
  # What every line has is said once, by the reader.
  gsub(' stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"', " ~", svg, fixed = TRUE)
}
all <- read("line.json")
rows <- vapply(all, function(icon) {
  line <- body("svg-line", icon$name)
  full <- body("svg-duotone-mono", icon$name)
  if (line == "") return("")
  paste(icon$name, icon$category, paste(unlist(icon$tags), collapse = ","), line, full, sep = "\t")
}, "")
rows <- rows[rows != ""]
out <- gzfile(file.path(here, "..", "assets", "parts", "icons.tsv.gz"), "wb", compression = 9)
writeLines(rows, out)
close(out)
cat(length(rows), "icons,", sum(!grepl("\t$", rows)), "filled in,", file.size(file.path(here, "..", "assets", "parts", "icons.tsv.gz")), "bytes\n")
