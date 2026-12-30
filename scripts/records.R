#!/usr/bin/env Rscript
# What is kept over time, a row a thing, in records/*.csv (docs/docs.md of the
# standards, Records). A file is never read whole by hand: this says what is
# asked of it, adds to it, and holds it to its columns.
#
#   Rscript scripts/records.R                         every record here, and how many rows
#   Rscript scripts/records.R --check                 stop where a record is not as it should be
#   Rscript scripts/records.R optimize                the last pass, and what is left to do
#   Rscript scripts/records.R optimize <word>         every row with the word, oldest first
#   Rscript scripts/records.R optimize <word> --plot <file.png>   those with numbers, over time
#   Rscript scripts/records.R optimize --add part=… item=… unit=ms before=12.3 after=0.3 status=done note=…
#   Rscript scripts/records.R optimize --take <n> before=… after=… note=…         row <n>, one that was left, is done
#   Rscript scripts/records.R todo                    what is open, by what it waits for
#   Rscript scripts/records.R todo --add item=… product=onyx status=plan note=…
#   Rscript scripts/records.R todo --take <n> [status=release] [note=…]            row <n> is done, or what is said
#   Rscript scripts/records.R todo --shipped onyx     its rows that waited for a release are done, as it is out
#
# date, version and commit are filled in where --add does not name them.

# What is told on the command line is read as it was typed where the shell has no language.
invisible(Sys.setlocale("LC_CTYPE", "en_US.UTF-8"))

here <- normalizePath(file.path(dirname(sub("^--file=", "", grep("^--file=", commandArgs(), value = TRUE)[1])), ".."))
setwd(here)

# Each record's columns in their order; those of numbers, those with a choice,
# and those that may be empty.
kinds <- list(
  optimize = list(
    columns = c("date", "version", "commit", "part", "item", "unit", "before", "after", "status", "note"),
    numbers = c("before", "after"),
    choices = list(status = c("done", "checked", "left"), unit = c("", "s", "ms", "us", "%", "MB", "KB", "GB", "count")),
    empty = c("version", "commit", "unit", "before", "after", "note")
  ),
  faults = list(
    columns = c("date", "version", "part", "kind", "seen", "cause", "test"),
    numbers = character(),
    choices = list(kind = c("data", "input", "language", "layout", "motion", "probe", "sound", "speed", "system")),
    empty = c("version", "test")
  ),
  todo = list(
    columns = c("item", "product", "status", "date", "note"),
    numbers = character(),
    choices = list(status = c("done", "none", "todo", "hand", "release", "plan", "ask"), product = c("emaki", "sekai", "onyx", "toki", "kotoba", "mado", "tabflip", "standards", "emaki.lol")),
    empty = c("date", "note")
  )
)

fail <- function(...) stop("records: ", ..., call. = FALSE)
path <- function(kind) file.path("records", paste0(kind, ".csv"))
quoted <- function(x) ifelse(grepl("[\",\n]|^\\s|\\s$", x), paste0("\"", gsub("\"", "\"\"", x), "\""), x)
lines_of <- function(d) c(paste(names(d), collapse = ","), if (nrow(d)) do.call(paste, c(lapply(d, quoted), sep = ",")))
load <- function(kind) {
  if (!kind %in% names(kinds)) fail("no record is called ", kind)
  if (!file.exists(path(kind))) return(as.data.frame(setNames(rep(list(character()), length(kinds[[kind]]$columns)), kinds[[kind]]$columns)))
  read.csv(path(kind), colClasses = "character", na.strings = character(), check.names = FALSE, encoding = "UTF-8")
}
save <- function(d, kind) {
  dir.create("records", showWarnings = FALSE)
  writeLines(enc2utf8(lines_of(d)), path(kind), useBytes = TRUE)
}

# What is wrong with a record, a line each.
wrong <- function(d, kind) {
  k <- kinds[[kind]]
  if (!identical(names(d), k$columns)) return(paste("its columns are", paste(names(d), collapse = ", "), "and not", paste(k$columns, collapse = ", ")))
  at <- function(bad, what) if (any(bad)) sprintf("row %d: %s", which(bad), what)
  said <- unlist(lapply(k$columns, function(n) {
    x <- d[[n]]
    c(
      if (!n %in% k$empty) at(!nzchar(x), paste(n, "is empty")),
      if (n %in% k$numbers) at(nzchar(x) & !grepl("^-?[0-9]+(\\.[0-9]+)?$", x), paste(n, "is no number (a range is its middle, and said in the note)")),
      if (n %in% names(k$choices)) at(nzchar(x) & !x %in% k$choices[[n]], paste(n, "is none of", paste(k$choices[[n]], collapse = ", "))),
      if (n == "date") at(nzchar(x) & is.na(as.Date(x, "%Y-%m-%d")), "date is not YYYY-MM-DD"),
      at(grepl("[\r\n]", x), paste(n, "has more than one line")),
      at(nchar(x) > 400, paste(n, "is longer than 400 letters: what it teaches goes in the document"))
    )
  }))
  if (kind == "optimize" && nrow(d)) {
    number <- nzchar(d$before) | nzchar(d$after)
    said <- c(said, at(number & !nzchar(d$unit), "a number with no unit"), at(nzchar(d$before) & !nzchar(d$after) & d$status != "left", "a number before and none after"))
  }
  if ("date" %in% names(d) && kind != "todo" && is.unsorted(d$date)) said <- c(said, "its rows are not oldest first")
  if (anyDuplicated(d)) said <- c(said, paste("row", which(duplicated(d)), "is there twice"))
  if (kind == "todo" && anyDuplicated(d[c("item", "product")])) said <- c(said, "an item is there twice for one product")
  said
}

say <- function(d) {
  for (i in seq_len(nrow(d))) {
    r <- d[i, ]
    figure <- if ("unit" %in% names(r) && nzchar(r$unit)) sprintf("  %s%s %s", if (nzchar(r$before)) paste(r$before, "-> ") else "", r$after, r$unit) else ""
    first <- if ("item" %in% names(r) && "part" %in% names(r)) sprintf("%s: %s", r$part, r$item) else if ("seen" %in% names(r)) sprintf("%s (%s): %s", r$part, r$kind, r$seen) else sprintf("%s, %s", r$item, r$product)
    status <- if ("status" %in% names(r)) paste0("  [", r$status, "]") else ""
    cat(sprintf("%4s  %s  %s%s%s\n", rownames(r), r$date, first, figure, status))
    for (n in intersect(c("cause", "test", "note"), names(r))) if (nzchar(r[[n]])) cat("        ", r[[n]], "\n", sep = "")
  }
}

git <- function(...) tryCatch(suppressWarnings(system2("git", c(...), stdout = TRUE, stderr = FALSE)), error = function(e) character())
version <- function() {
  if (!file.exists("Cargo.toml")) return("")
  v <- sub('^version = "(.*)".*$', "\\1", grep('^version = "', readLines("Cargo.toml"), value = TRUE))
  if (length(v)) v[1] else ""
}

args <- commandArgs(TRUE)
if (!length(args)) {
  for (f in list.files("records", "\\.csv$")) cat(sprintf("%-14s %d rows\n", f, nrow(load(sub("\\.csv$", "", f)))))
  quit()
}
if (args[1] == "--check") {
  bad <- FALSE
  for (f in list.files("records", "\\.csv$")) {
    kind <- sub("\\.csv$", "", f)
    if (!kind %in% names(kinds)) fail(f, " is no record this script knows")
    d <- load(kind)
    said <- wrong(d, kind)
    if (!length(said) && !identical(enc2utf8(lines_of(d)), readLines(path(kind), encoding = "UTF-8"))) said <- "it is not written as this script writes it (--check --mend)"
    if (length(said) && "--mend" %in% args && !length(wrong(d, kind))) { save(d, kind); said <- character() }
    if (length(said)) { bad <- TRUE; cat(paste0(f, ": ", said, "\n"), sep = "") }
  }
  if (bad) quit(status = 1)
  quit()
}

# What an open row of the to-do list waits for, in the order it is told.
waits <- data.frame(
  status = c("ask", "release", "todo", "plan", "hand"),
  said = c("Waits for the owner's answer", "Made, and out with the next release", "To do", "Thought of or agreed, not begun", "Made, and only a person can try it")
)

kind <- args[1]
d <- load(kind)
rest <- args[-1]
if (kind == "todo" && length(rest) && rest[1] == "--shipped") {
  its <- d$product == c(rest, "")[2] & d$status == "release"
  if (!any(its)) quit()
  d$status[its] <- "done"
  d$date[its] <- format(Sys.Date())
  save(d, kind)
  say(d[its, ])
  quit()
}
if (length(rest) && rest[1] %in% c("--add", "--take")) {
  # A row that was left is taken up as it stands: what is said now goes over it.
  n <- if (rest[1] == "--take") suppressWarnings(as.integer(rest[2]))
  if (length(n) && (is.na(n) || !n %in% seq_len(nrow(d)))) fail("no such row")
  # The rows are numbered anew once one is taken, and the next number would be another's.
  open <- c("left", waits$status)
  if (length(n) && "status" %in% names(d) && !d$status[n] %in% open) fail("row ", n, " is ", d$status[n], ", and only one that is open can be taken: list them again for the numbers of now")
  given <- strsplit(sub("=", "\u0001", rest[-seq_len(1 + length(n))], fixed = TRUE), "\u0001", fixed = TRUE)
  given <- setNames(vapply(given, function(g) if (length(g) > 1) g[2] else "", ""), vapply(given, `[`, "", 1))
  strange <- setdiff(names(given), kinds[[kind]]$columns)
  if (length(strange)) fail("no column is called ", paste(strange, collapse = ", "))
  row <- if (length(n)) unlist(d[n, ]) else setNames(rep("", length(kinds[[kind]]$columns)), kinds[[kind]]$columns)
  if ("date" %in% names(row)) row["date"] <- format(Sys.Date())
  if ("version" %in% names(row)) row["version"] <- version()
  if ("commit" %in% names(row)) row["commit"] <- c(git("rev-parse", "--short=7", "HEAD"), "")[1]
  if (length(n)) row["status"] <- "done"
  row[names(given)] <- given
  new <- rbind(if (length(n)) d[-n, , drop = FALSE] else d, as.data.frame(as.list(row), check.names = FALSE))
  new <- if (kind == "todo") new[order(match(new$item, unique(d$item))), , drop = FALSE] else new[order(new$date), , drop = FALSE]
  rownames(new) <- NULL
  said <- wrong(new, kind)
  if (length(said)) fail(paste(said, collapse = "; "))
  save(new, kind)
} else if (length(rest)) {
  hit <- Reduce(`|`, lapply(d, function(x) grepl(rest[1], x, ignore.case = TRUE)))
  d <- d[hit, , drop = FALSE]
  if ("--plot" %in% rest) {
    d <- d[nzchar(d$after), , drop = FALSE]
    if (!nrow(d)) fail("none of those has a number")
    png(rest[which(rest == "--plot") + 1], 1600, 900, res = 160)
    par(mar = c(4, 4, 2, 1), las = 1)
    units <- unique(d$unit)
    par(mfrow = c(length(units), 1))
    for (u in units) {
      x <- d[d$unit == u, ]
      at <- as.Date(x$date)
      top <- max(as.numeric(c(x$before, x$after)), na.rm = TRUE)
      plot(at, as.numeric(x$after), ylim = c(0, top), pch = 19, xlab = "", ylab = u, main = rest[1], bty = "l")
      segments(at, as.numeric(x$before), at, as.numeric(x$after), col = "grey60")
      points(at, as.numeric(x$before), pch = 1)
    }
    invisible(dev.off())
  } else {
    say(d)
  }
} else if (nrow(d)) {
  if (kind == "todo") {
    for (i in seq_len(nrow(waits))) {
      its <- d[d$status == waits$status[i], ]
      if (nrow(its)) cat(waits$said[i], "\n", sep = "")
      say(its[order(match(its$product, kinds$todo$choices$product)), ])
      if (nrow(its)) cat("\n")
    }
  } else if (kind == "optimize") {
    last <- d$date == max(d$date)
    cat("The last pass, to", paste(unique(d$commit[last & nzchar(d$commit)]), collapse = ", "), "\n")
    say(d[last & d$status != "left", ])
    cat("\nLeft to do\n")
    say(d[d$status == "left", ])
  } else {
    say(tail(d, 20))
  }
}
