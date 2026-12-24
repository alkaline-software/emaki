#!/usr/bin/env Rscript
# The cursors, drawn from cursors.tsv into assets/ (docs/components.md of the
# standards, The cursors).
#   Rscript crates/cursors/draw/cursors.R
#
# A line of the table: the cursor's name; the point of it that presses, x,y on
# its 32 units; how it is turned (degrees round the middle, or mirror); and its
# parts, a bar between, each a kind, a width and a path:
#   line         a stroke of the ink with the white edge round it
#   hollow       the same the other way about: white with an edge of the ink
#   solid        a filled shape of the ink, its corners round
#   accent       a filled shape of the accent, on the ink and its edge
#   accent-line  a stroke of it
#   cut          a thin line of white in the ink, as between two fingers
#   mark         a line of white on the accent
# Every edge is under every ink, so parts that meet are one shape.

here <- dirname(normalizePath(sub("^--file=", "", grep("^--file=", commandArgs(FALSE), value = TRUE))))
INK <- "#1b1b1a"; EDGE <- "#ffffff"; ACCENT <- "#2D6CA8"
AROUND <- 2.5 # The edge, both sides together.
table <- read.delim(file.path(here, "cursors.tsv"), quote = "", colClasses = "character")

path <- function(d, stroke, width, fill = "none") sprintf('<path d="%s" fill="%s" stroke="%s" stroke-width="%g" stroke-linecap="round" stroke-linejoin="round"/>', d, fill, stroke, width)
part <- function(p) {
  kind <- sub(" .*", "", p)
  width <- suppressWarnings(as.numeric(strsplit(p, " ")[[1]][2]))
  d <- sub("^\\S+ \\S+ ", "", p)
  switch(kind,
    line = c(path(d, EDGE, width + AROUND), path(d, INK, width), ""),
    hollow = c(path(d, INK, width + AROUND), path(d, EDGE, width), ""),
    solid = c(path(d, EDGE, 4.3, EDGE), path(d, INK, 1.8, INK), ""),
    accent = c(path(d, EDGE, 3.4, EDGE), "", path(d, ACCENT, 1, ACCENT)),
    "accent-line" = c(path(d, EDGE, width + AROUND), "", path(d, ACCENT, width)),
    cut = c("", "", path(d, EDGE, 1.1)),
    mark = c("", "", path(d, EDGE, 1.7)),
    stop("cursors: no such part: ", kind))
}
unlink(list.files(file.path(here, "../assets"), "\\.svg$", full.names = TRUE))
for (i in seq_len(nrow(table))) {
  drawn <- vapply(strsplit(table$parts[i], " | ", fixed = TRUE)[[1]], part, character(3))
  turn <- table$turn[i]
  by <- if (!nzchar(turn)) "" else if (turn == "mirror") ' transform="matrix(-1 0 0 1 32 0)"' else sprintf(' transform="rotate(%s 16 16)"', turn)
  cat(sprintf('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32" width="32" height="32"><g%s>%s</g></svg>\n', by, paste(t(drawn), collapse = "")), file = file.path(here, "../assets", paste0(table$cursor[i], ".svg")))
}
cat(nrow(table), "cursors\n")
