#!/usr/bin/env Rscript
# The Windows installers, built in the Windows virtual machine on this Mac
# (docs/release.md, Windows on this Mac): the tag's source is sent
# to the machine, release-windows-vm.ps1 tests and builds it there for both
# chips, and the files come back under the names the release has them by.
#
#   Rscript scripts/release-windows.R v0.9.0             both chips, with the core's tests, into dist/
#   Rscript scripts/release-windows.R v0.9.0 --chips=arm64
#   Rscript scripts/release-windows.R v0.9.0 --no-tests
#   Rscript scripts/release-windows.R v0.9.0 --keep      the build stays in the machine
#   --source=<file.tar.gz>   an archive of the source in place of the tag's
#   --out=<folder>           dist/ unless said
#   --vm=<name or ID>        "Windows 11" unless said
#
# The machine has to be running; release-vm.sh starts it with the memory a
# build wants, and by hand it is:
#   /Applications/VMPal.app/Contents/Helpers/VMPalMachine.app/Contents/MacOS/VMPalMachine --cli start "Windows 11" --background --wait

args <- commandArgs(trailingOnly = TRUE)
opt <- function(name, default = NULL) {
  v <- grep(paste0("^--", name, "="), args, value = TRUE)
  if (length(v)) sub("^[^=]*=", "", v[1]) else default
}
fail <- function(...) {
  cat("release-windows: ", ..., "\n", sep = "", file = stderr())
  quit(status = 1)
}
here <- dirname(normalizePath(sub("^--file=", "", grep("^--file=", commandArgs(), value = TRUE)[1])))
tag <- grep("^--", args, value = TRUE, invert = TRUE)
if (length(tag) != 1) fail("name the tag, as in v0.9.0")
version <- sub("^v", "", tag)
chips <- strsplit(opt("chips", "arm64,x64"), ",")[[1]]
if (!length(chips) || !all(chips %in% c("arm64", "x64"))) fail("--chips takes arm64, x64 or both")
vm <- opt("vm", "Windows 11")
out <- opt("out", file.path(dirname(here), "dist"))
dir.create(out, recursive = TRUE, showWarnings = FALSE)
out <- normalizePath(out)

# vmpal's command line, linked or inside the app.
vmpal <- Sys.which("vmpal")
app <- "/Applications/VMPal.app/Contents/Helpers/VMPalMachine.app/Contents/MacOS/VMPalMachine"
lead <- character()
if (!nzchar(vmpal)) {
  vmpal <- app
  lead <- "--cli"
}
if (!file.exists(vmpal)) fail("VMPal is not on this Mac")
run <- function(...) system2(vmpal, shQuote(c(lead, ...)))
need <- function(what, ...) if (run(...) != 0) fail(what)
ps <- function(line) c("exec", vm, "--timeout", "6h", "--", "powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", line)
need(paste0("the machine cannot run commands; start it with: ", vmpal, " ", paste(lead, collapse = " "), " start \"", vm, "\" --background --wait"), "wait", vm, "--timeout", "30s")

work <- tempfile("release-windows-")
tree <- file.path(work, "tree")
dir.create(tree, recursive = TRUE)
source <- file.path(work, "source.tar.gz")
packed <- opt("source")
if (is.null(packed)) {
  packed <- file.path(work, "tag.tar.gz")
  if (system2("git", c("-C", shQuote(dirname(here)), "archive", "--format=tar.gz", "-o", shQuote(packed), shQuote(paste0(tag, "^{commit}")))) != 0)
    fail("no source at ", tag)
} else if (!file.exists(packed)) fail("no archive at ", packed)
# Windows makes a symbolic link only for an administrator, so the archive
# sent there holds the file a link points at in its place.
if (system2("tar", c("-xzf", shQuote(packed), "-C", shQuote(tree))) != 0 ||
    system2("tar", c("--no-mac-metadata", "--no-xattrs", "-chzf", shQuote(source), "-C", shQuote(tree), ".")) != 0)
  fail("the source cannot be packed")
toml <- readLines(file.path(tree, "Cargo.toml"))
said <- sub('^version = "(.*)"$', "\\1", grep('^version = "', toml, value = TRUE)[1])
if (!identical(said, version)) fail("the source says ", said, " and the tag ", version)

need("C:\\build\\emaki cannot be made", ps("-Command"), "New-Item -ItemType Directory -Force C:\\build\\emaki\\in | Out-Null")
need("the source did not reach the machine", "cp", source, paste0(vm, ":C:\\build\\emaki\\in\\source.tar.gz"))
need("the script did not reach the machine", "cp", file.path(here, "release-windows-vm.ps1"), paste0(vm, ":C:\\build\\emaki\\in\\release-windows-vm.ps1"))
unlink(work, recursive = TRUE)
need("the build stopped; what it compiled is in C:\\build\\emaki, and the next run goes on from it", ps("-File"), "C:\\build\\emaki\\in\\release-windows-vm.ps1",
     "-Chips", paste(chips, collapse = ","), if ("--no-tests" %in% args) "-NoTests")

# Back here, and each looked at: the feed names the package beside it, by
# its size and its SHA-256, and the installer is a Windows program.
for (chip in chips) {
  setup <- sprintf("Emaki-windows-%s-setup.exe", chip)
  nupkg <- sprintf("AlkalineSoftware.Emaki-%s-win-%s-full.nupkg", version, chip)
  feed <- sprintf("releases.win-%s.json", chip)
  for (f in c(setup, nupkg, feed)) need(paste(f, "did not come back"), "cp", paste0(vm, ":C:\\build\\emaki\\out\\", f), file.path(out, f))
  json <- paste(readLines(file.path(out, feed), warn = FALSE), collapse = "")
  sum <- toupper(sub(" .*", "", system2("shasum", c("-a", "256", shQuote(file.path(out, nupkg))), stdout = TRUE)))
  for (want in c(sprintf('"Version":"%s"', version), sprintf('"FileName":"%s"', nupkg), sprintf('"SHA256":"%s"', sum), sprintf('"Size":%d', as.integer(file.size(file.path(out, nupkg))))))
    if (!grepl(want, json, fixed = TRUE)) fail(feed, " does not say ", want)
  if (!identical(readBin(file.path(out, setup), "raw", 2), charToRaw("MZ"))) fail(setup, " is not a Windows program")
  cat(sprintf("%s  %.1f MB\n%s  %.1f MB\n%s\n", setup, file.size(file.path(out, setup)) / 1e6, nupkg, file.size(file.path(out, nupkg)) / 1e6, feed))
}
clean <- "Remove-Item C:\\build\\emaki -Recurse -Force -ErrorAction SilentlyContinue; if (Test-Path C:\\build\\emaki) { exit 1 }"
if (!"--keep" %in% args) need("C:\\build\\emaki is still in the machine", ps("-Command"), clean)
cat("built in ", vm, ", unsigned: ", out, "\n", sep = "")
