# in-place.R: do words stay on their pixels as they begin to be written in?
#
#   Rscript scripts/in-place.R <before.png> <after.png> <x,y,w,h> [scale]
#
# Two pictures of one window, before the press that begins the writing and
# after it, and the box round the words in the window's points. The
# letters of the first are laid over those of the second, up to seven device
# pixels each way, and where they fit best is said: 0,0 is the only good answer.
# The rest of a difference is the caret and the edges of what is lit. The
# letters are what stands farthest from the box's own ground, whatever the ink.
suppressPackageStartupMessages(library(png))
a <- commandArgs(TRUE)
scale <- if (length(a) > 3) as.numeric(a[4]) else 2
b <- round(as.numeric(strsplit(a[3], ",")[[1]]) * scale)
ink <- function(f) {
  p <- readPNG(f)
  p <- p[seq(b[2] + 1, b[2] + b[4]), seq(b[1] + 1, b[1] + b[3]), , drop = FALSE]
  g <- 0.3 * p[, , 1] + 0.59 * p[, , 2] + 0.11 * p[, , 3]
  # The ground is the shade most of the box has; what stands off it by less
  # than two fifths of the most is an edge or what is lit.
  shades <- table(round(g, 2))
  off <- abs(g - as.numeric(names(shades)[which.max(shades)]))
  m <- off / max(off, 1e-9) - 0.4
  m[m < 0] <- 0
  m
}
from <- ink(a[1]); to <- ink(a[2]); r <- 7
ys <- (r + 1):(nrow(from) - r); xs <- (r + 1):(ncol(from) - r)
all <- expand.grid(dx = -r:r, dy = -r:r)
all$off <- mapply(function(dx, dy) sum(abs(from[ys, xs] - to[ys + dy, xs + dx])), all$dx, all$dy)
best <- all[order(all$off, abs(all$dx) + abs(all$dy)), ][1, ]
cat(sprintf("moved %d,%d device pixels; %.1f%% of the ink differs there\n", best$dx, best$dy, 100 * best$off / max(1e-9, sum(from[ys, xs]))))
if (best$dx != 0 || best$dy != 0) quit(status = 1)
