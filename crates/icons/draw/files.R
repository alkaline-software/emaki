# The icons files and folders wear, written from two tables.
#   Rscript crates/icons/draw/files.R
#
# files.tsv says how each icon is drawn and in what color:
#   k:<name>      Kubai's own two-tone icon (kubai/duotone/)
#   m:<name>      a mark drawn here on Kubai's grid (marks/)
#   tile:<word>   one to three letters on a plate
#   hex:<word>    the same on C's hexagon
#   office:<app>  Word's page, Excel's cells, PowerPoint's slide
#   +<badge>      any of them with a badge at the lower right
# folders.tsv says what the badge of a folder is: one of Kubai's line icons
# (kubai/glyphs/), a mark (=name) or letters (~word).
#
# An icon has one color, whole in its details and thin (LIGHT) in its body, so
# it stands on any ground and still reads as a mask in one ink.

here <- dirname(normalizePath(sub("^--file=", "", grep("^--file=", commandArgs(FALSE), value = TRUE))))
out <- file.path(here, "../assets/files")
LIGHT <- 0.36

read <- function(path) paste(readLines(path, warn = FALSE), collapse = "\n")
num <- function(x) format(round(x, 3), trim = TRUE, drop0trailing = TRUE, scientific = FALSE)

# A color as it is drawn in one appearance: dark enough on a light window, light
# enough on a dark one, its hue kept (in OKLCH).
toned <- function(hex, dark) {
  rgb <- as.vector(col2rgb(hex)) / 255
  lin <- ifelse(rgb <= 0.04045, rgb / 12.92, ((rgb + 0.055) / 1.055)^2.4)
  lms <- (matrix(c(0.4122214708, 0.2119034982, 0.0883024619, 0.5363325363, 0.6806995451, 0.2817188376, 0.0514459929, 0.1073969566, 0.6299787005), 3) %*% lin)^(1 / 3)
  lab <- as.vector(matrix(c(0.2104542553, 1.9779984951, 0.0259040371, 0.7936177850, -2.4285922050, 0.7827717662, -0.0040720468, 0.4505937099, -0.8086757660), 3) %*% lms)
  l <- if (dark) max(lab[1], 0.76) else min(lab[1], 0.56)
  chroma <- sqrt(lab[2]^2 + lab[3]^2)
  hue <- atan2(lab[3], lab[2])
  if (dark) chroma <- min(chroma, 0.15)
  repeat {
    m <- matrix(c(1, 1, 1, 0.3963377774, -0.1055613458, -0.0894841775, 0.2158037573, -0.0638541728, -1.2914855480), 3) %*% c(l, chroma * cos(hue), chroma * sin(hue))
    back <- as.vector(matrix(c(4.0767416621, -1.2684380046, -0.0041960863, -3.3077115913, 2.6097574011, -0.7034186147, 0.2309699292, -0.3413193965, 1.7076147010), 3) %*% m^3)
    if (all(back > -0.001 & back < 1.001) || chroma < 0.004) break
    chroma <- chroma * 0.97
  }
  back <- pmin(pmax(back, 0), 1)
  rgb(t(ifelse(back <= 0.0031308, back * 12.92, 1.055 * back^(1 / 2.4) - 0.055)))
}

# A rounded alphabet of single strokes, 4 wide and 6 high but for those named in
# WIDE. ^ is a lambda, the Lisps' sign.
LETTERS_DRAWN <- c(
  A = "M0 6L2 0L4 6M.75 4H3.25", B = "M0 0V6H2.5A1.55 1.55 0 0 0 2.5 2.9H0M0 0H2.2A1.45 1.45 0 0 1 2.2 2.9", C = "M4 1.4A2 2 0 0 0 0 2V4A2 2 0 0 0 4 4.6",
  D = "M0 0V6H1.6A2.4 2.4 0 0 0 4 3.6V2.4A2.4 2.4 0 0 0 1.6 0Z", E = "M3.6 0H0V6H3.6M0 3H3", F = "M3.6 0H0V6M0 3H3", G = "M3.9 1.3A2 2 0 0 0 0 2V4A2 2 0 0 0 4 4V3.3H2.5",
  H = "M0 0V6M4 0V6M0 3H4", I = "M0 0V6", J = "M3.4 0V4.2A1.7 1.7 0 0 1 0 4.2", K = "M0 0V6M3.8 0L0 3.5M1.5 2.2L4 6", L = "M0 0V6H3.5", M = "M0 6V0L2.3 3.5L4.6 0V6", N = "M0 6V0L4 6V0",
  O = "M0 2A2 2 0 0 1 4 2V4A2 2 0 0 1 0 4Z", P = "M0 6V0H2.2A1.75 1.75 0 0 1 2.2 3.5H0", Q = "M0 2A2 2 0 0 1 4 2V4A2 2 0 0 1 0 4ZM2.7 4.5L4.2 6.2", R = "M0 6V0H2.2A1.75 1.75 0 0 1 2.2 3.5H0M2 3.5L4 6",
  S = "M3.8 1.2C3.4 .4 2.7 0 2 0C.9 0 .1 .6 .1 1.5C.1 3.4 3.9 2.6 3.9 4.5C3.9 5.4 3.1 6 2 6C1.2 6 .5 5.6 .1 4.8", T = "M0 0H4M2 0V6", U = "M0 0V4A2 2 0 0 0 4 4V0", V = "M0 0L2 6L4 0", W = "M0 0L1.3 6L2.8 1.8L4.3 6L5.6 0",
  X = "M0 0L4 6M4 0L0 6", Y = "M0 0L2 3L4 0M2 3V6", Z = "M0 0H4L0 6H4", "5" = "M3.6 0H.6L.3 2.8C1.8 1.9 4 2.3 4 4.1C4 6.4 .8 6.6 .1 4.9",
  "+" = "M1.7 1.3V4.7M0 3H3.4", "#" = "M1.4 .4L.8 5.6M3.2 .4L2.6 5.6M.2 2H4M0 4H3.8", "^" = "M.3 0H1.2L4 6M2.1 2L0 6"
)
WIDE <- c(I = 0, J = 3.4, L = 3.5, E = 3.6, F = 3.6, M = 4.6, W = 5.6, "+" = 3.4)
word <- function(text, x, y, high, stroke, ink = "{d}") {
  chars <- strsplit(text, "")[[1]]
  unknown <- setdiff(chars, names(LETTERS_DRAWN))
  if (length(unknown)) stop("no letter drawn for ", unknown, " in ", text)
  w <- ifelse(chars %in% names(WIDE), WIDE[chars], 4)
  k <- high / 6
  at <- c(0, cumsum(w + 2.1))[seq_along(chars)] - (sum(w) + 2.1 * (length(chars) - 1)) / 2
  paste0('<path transform="translate(', num(x + at * k), " ", num(y - high / 2), ") scale(", num(k), ')" d="', LETTERS_DRAWN[chars], '" fill="none" stroke="', ink, '" stroke-width="', num(stroke / k), '" stroke-linecap="round" stroke-linejoin="round"/>', collapse = "\n")
}

PLATE <- '<rect x="1" y="1" width="14" height="14" rx="3.8" fill="{l}"/>'
HEX <- '<path d="M8.9 1.3L13.4 3.9Q14.4 4.5 14.4 5.6V10.4Q14.4 11.5 13.4 12.1L8.9 14.7Q8 15.2 7.1 14.7L2.6 12.1Q1.6 11.5 1.6 10.4V5.6Q1.6 4.5 2.6 3.9L7.1 1.3Q8 .8 8.9 1.3Z" fill="{l}"/>'
PAGE <- '<path d="M2.5 4.6Q2.5 1 6 1H8.8Q10 1 10.9 1.9L12.6 3.6Q13.5 4.5 13.5 5.7V11.4Q13.5 15 10 15H6Q2.5 15 2.5 11.4Z" fill="{l}"/>'
CELLS <- '<rect x="1" y="1.6" width="14" height="12.8" rx="3.4" fill="{l}"/>\n<path d="M1 6H4.4M1 10H4.4M11.6 6H15M11.6 10H15" fill="none" stroke="{cut}" stroke-width=".9"/>'
SLIDE <- '<rect x=".8" y="2" width="14.4" height="10" rx="3" fill="{l}"/>\n<path d="M8 12V14.4M5.4 14.6H10.6" fill="none" stroke="{l}" stroke-width="1.4" stroke-linecap="round"/>'
# With a badge the letters make room for it.
tile <- function(t, badge = FALSE) paste(PLATE, if (badge) word(t, if (nchar(t) > 1) 6.9 else 6.2, 5.9, c(5, 4.1, 3)[min(nchar(t), 3)], c(1.5, 1.2, 0.95)[min(nchar(t), 3)]) else switch(min(nchar(t), 3), word(t, 8, 8, 7.4, 1.6), word(t, 8, 8, 5.8, 1.4), word(t, 8, 8, 3.9, 1.1)), sep = "\n")
hex <- function(t) paste(HEX, if (nchar(t) > 1) word(t, 8, 8, 4.6, 1.25) else word(t, 8, 8, 6, 1.6), sep = "\n")
office <- function(app, badge) {
  switch(app,
    word = paste(PAGE, if (badge) word("W", 6.6, 6, 3.9, 1.25) else word("W", 8, 8.6, 4.8, 1.45), sep = "\n"),
    excel = paste(CELLS, if (badge) word("X", 5.8, 5.6, 4, 1.45) else word("X", 8, 8, 5.4, 1.6), sep = "\n"),
    powerpoint = paste(SLIDE, if (badge) word("P", 5.6, 6, 4.2, 1.45) else word("P", 8.2, 7, 5, 1.6), sep = "\n")
  )
}

inside <- function(svg) sub("(?s)^.*?<svg[^>]*>\\s*(.*?)\\s*</svg>\\s*$", "\\1", svg, perl = TRUE)

# The shapes of a mark, light ones gathered under one opacity as they come, and
# what is cut taken out of all of it.
layered <- function(shapes) {
  parts <- regmatches(shapes, gregexpr("<[^>]+/>", shapes))[[1]]
  cut <- grepl("{cut}", parts, fixed = TRUE)
  body <- parts[!cut]
  light <- grepl("{l}", body, fixed = TRUE)
  runs <- rle(light)
  ends <- cumsum(runs$lengths)
  drawn <- vapply(seq_along(ends), function(i) {
    s <- paste(body[(ends[i] - runs$lengths[i] + 1):ends[i]], collapse = "")
    if (runs$values[i]) paste0('<g opacity="', LIGHT, '">', gsub("{l}", "{d}", s, fixed = TRUE), "</g>") else s
  }, "")
  drawn <- paste(drawn, collapse = "")
  if (!any(cut)) return(drawn)
  paste0(hole("holes", gsub("{cut}", "#000", paste(parts[cut], collapse = ""), fixed = TRUE)), '<g mask="url(#holes)">', drawn, "</g>")
}
hole <- function(id, black) paste0('<mask id="', id, '" maskUnits="userSpaceOnUse" x="-1" y="-1" width="18" height="18"><rect x="-1" y="-1" width="18" height="18" fill="#fff"/>', black, "</mask>")

line <- function(d, w = 1.1) paste0('<path d="', d, '" fill="none" stroke="#000" stroke-width="', w, '" stroke-linecap="round" stroke-linejoin="round"/>')
solid <- function(d) paste0('<path d="', d, '" fill="#000" stroke="#000" stroke-width=".5" stroke-linejoin="round"/>')
BADGES <- list(
  macro = list("#B7791F", solid("M.6 -2.2L-1.5 .4H0L-.6 2.2L1.5 -.4H0Z")),
  template = list("#7A5AC2", '<path d="M-1.9 -1.9H1.9V-.8H-1.9ZM-1.9 0H-.4V1.9H-1.9ZM.6 0H1.9V1.9H.6Z" fill="#000"/>'),
  old = list("#6B7280", line("M0 -1.6V.2L1.2 1")),
  show = list("#0E8A8A", solid("M-.9 -1.5L1.6 0L-.9 1.5Z")),
  binary = list("#64748B", line("M-1.5 -1.3V1.3M1.4 -.4V.4A.9 .9 0 0 1 -.1 .4V-.4A.9 .9 0 0 1 1.4 -.4Z", 0.95)),
  open = list("#2F855A", line("M-1.7 .2L-.5 1.4L1.7 -1.2")),
  lock = list("#B4394A", paste0('<rect x="-1.7" y="-.4" width="3.4" height="2.4" rx=".7" fill="#000"/>', line("M-1 -.4V-1.1A1 1 0 0 1 1 -1.1V-.4", 0.8))),
  config = list("#6B7280", paste0(line("M-1.8 -1H1.8M-1.8 1H1.8", 0.8), '<circle cx="-.6" cy="-1" r=".85" fill="#000"/><circle cx=".7" cy="1" r=".85" fill="#000"/>')),
  ignore = list("#6B7280", line("M-1.6 0H1.6", 1.2)),
  test = list("#2F855A", line("M-1.7 .2L-.5 1.4L1.7 -1.2")),
  map = list("#4C6EB5", line("M-1.5 1.5L1.4 -1.4M-.6 -1.5H1.5V.6")),
  made = list("#6B7280", line("M-1.4 -1.2L.2 0L-1.4 1.2M.6 1.4H1.7", 0.95)),
  data = list("#C97B12", '<ellipse cx="0" cy="-1.2" rx="1.8" ry=".8" fill="#000"/><path d="M-1.8 -.4Q0 .8 1.8 -.4V1.3Q0 2.5 -1.8 1.3Z" fill="#000"/>'),
  def = list("#4C6EB5", word("D", 0.1, 0, 2.9, 0.95, "#000")),
  server = list("#475569", word("S", 0, 0, 2.9, 0.95, "#000")),
  client = list("#0E8A8A", word("C", 0, 0, 2.9, 0.95, "#000"))
)

# A disc at the lower right with its sign cut out of it, in a hole cut out of
# what it stands on.
badged <- function(drawn, sign, ink, r = 3.7, at = 11.9) {
  paste0(hole("room", paste0('<circle cx="', at, '" cy="', at, '" r="', r + 0.9, '" fill="#000"/>')), '<g mask="url(#room)">', drawn, "</g>",
    hole("sign", paste0('<g transform="translate(', at, " ", at, ')">', sign, "</g>")), '<circle cx="', at, '" cy="', at, '" r="', r, '" fill="', ink, '" mask="url(#sign)"/>')
}

kubai <- function(name) gsub('opacity="0.4"', paste0('opacity="', LIGHT, '"'), gsub("currentColor", "{d}", inside(read(file.path(here, "kubai/duotone", paste0(name, ".svg")))), fixed = TRUE), fixed = TRUE)
mark <- function(name) layered(inside(read(file.path(here, "marks", paste0(name, ".svg")))))

# A mark as a badge's sign: its dark shapes, and the light ones that are lines.
sign_of <- function(name) {
  parts <- regmatches(s <- read(file.path(here, "marks", paste0(name, ".svg"))), gregexpr("<[^>]+/>", s))[[1]]
  gsub("\\{[dl]\\}", "#000", paste(parts[grepl("{d}", parts, fixed = TRUE) | grepl('fill="none"', parts, fixed = TRUE)], collapse = ""))
}

write <- function(name, drawn) {
  for (dark in c(FALSE, TRUE)) {
    s <- drawn$svg
    s <- gsub("{d}", toned(drawn$color, dark), s, fixed = TRUE)
    if (!is.null(drawn$ink)) s <- gsub("{ink}", toned(drawn$ink, dark), s, fixed = TRUE)
    writeLines(paste0('<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16">', s, "</svg>"), file.path(out, if (dark) "dark" else "light", paste0(name, ".svg")), useBytes = TRUE)
  }
}

for (d in c("light", "dark")) {
  dir.create(file.path(out, d), recursive = TRUE, showWarnings = FALSE)
  unlink(list.files(file.path(out, d), full.names = TRUE))
}

table <- function(name) read.delim(file.path(here, name), colClasses = "character", quote = "", comment.char = "", encoding = "UTF-8")
files <- table("files.tsv")
for (i in seq_len(nrow(files))) {
  bits <- strsplit(files$drawn[i], "+", fixed = TRUE)[[1]]
  # A plus may be a letter (C++'s "C+"): a badge is a plus and a known name.
  badge <- if (length(bits) > 1 && bits[length(bits)] %in% names(BADGES)) bits[length(bits)]
  base <- if (is.null(badge)) files$drawn[i] else substr(files$drawn[i], 1, nchar(files$drawn[i]) - nchar(badge) - 1)
  kind <- sub(":.*", "", base)
  what <- sub("^[^:]*:", "", base)
  svg <- switch(kind, k = kubai(what), m = mark(what), tile = layered(tile(what, !is.null(badge))), hex = layered(hex(what)), office = layered(office(what, !is.null(badge))), stop("no way to draw ", files$drawn[i]))
  ink <- if (!is.null(badge)) BADGES[[badge]][[1]]
  if (!is.null(badge)) svg <- badged(svg, BADGES[[badge]][[2]], "{ink}")
  write(files$icon[i], list(svg = svg, color = files$color[i], ink = ink))
}

BLUE <- "#3F78B8"
folders <- table("folders.tsv")
for (open in c(FALSE, TRUE)) {
  body <- kubai(if (open) "folder-open" else "folder")
  end <- if (open) "_open" else ""
  write(paste0("_folder", end), list(svg = body, color = BLUE))
  for (i in seq_len(nrow(folders))) {
    m <- folders$mark[i]
    sign <- if (startsWith(m, "=")) {
      paste0('<g transform="scale(.32) translate(-8 -8)">', sign_of(substring(m, 2)), "</g>")
    } else if (startsWith(m, "~")) {
      word(substring(m, 2), 0, 0, if (nchar(m) > 2) 2.8 else 3.6, if (nchar(m) > 2) 0.85 else 1, "#000")
    } else {
      paste0('<g transform="scale(.2) translate(-12 -12)">', gsub("currentColor", "#000", inside(read(file.path(here, "kubai/glyphs", paste0(m, ".svg")))), fixed = TRUE), "</g>")
    }
    write(paste0("folder_", folders$folder[i], end), list(svg = badged(body, sign, "{ink}", 3.9, 11.6), color = BLUE, ink = folders$color[i]))
  }
}
cat(nrow(files), "files,", nrow(folders), "folders\n")
