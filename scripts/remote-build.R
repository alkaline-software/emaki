#!/usr/bin/env Rscript
# From a session on a remote computer (Connected Devices): build the dev
# build here, where the computing power is, and relaunch it on the
# person's computer, keeping their checkout of this repository in step
# with this one (docs/running.md). Nothing is compiled there: the
# person's computer may be a small one.
#
#   Rscript scripts/remote-build.R            send the changes there, build here, send the app, relaunch there
#   Rscript scripts/remote-build.R --send     send them only
#   Rscript scripts/remote-build.R --commit   after a commit here: the commit there too
#   Rscript scripts/remote-build.R --folder   build in a folder of its own there, never in the checkout
#   Rscript scripts/remote-build.R --release  the end of a release (docs/release.md, steps 8 and 9): the
#                                             published app installed there, the dev build's files deleted
#                                             there, and the installed app opened after the turn
#   --to=<host>                               the person's computer, when not SSH_CONNECTION's
#
# How it works, and trusting a new way to the person's computer:
# docs/remote.md.
#
# The checkout there is the one at the same place under the home. A file
# there is written over only when it is as its last commit has it, or as
# this script last sent it: anything else there is the person's, and
# nothing is sent; the files are named. It is used only when it is this
# repository, on the same branch, at the same commit. Otherwise, or with
# none there, the build goes in ~/Library/Caches/emaki-dev/emaki there.
# Files go by rsync, each written beside itself and moved in, and are
# checked after by their hashes. A changed file arrives with the time it
# arrives at, so cargo builds it again.

args <- commandArgs(trailingOnly = TRUE)
has <- function(flag) flag %in% args
opt <- function(name) {
  v <- grep(paste0("^--", name, "="), args, value = TRUE)
  if (length(v)) sub("^[^=]*=", "", v[1]) else NA_character_
}
say <- function(...) cat(..., "\n", sep = "")
fail <- function(...) {
  cat(..., "\n", sep = "", file = stderr())
  quit(status = 1)
}
q <- function(x) shQuote(x, type = "sh")

host <- opt("to")
if (is.na(host)) host <- strsplit(Sys.getenv("SSH_CONNECTION"), " ", fixed = TRUE)[[1]][1]
if (is.na(host) || !nzchar(host)) fail("SSH_CONNECTION is not set: this is not a session on a remote computer. Build and relaunch here.")
# A path there as rsync and git write it, `host:path`. An IPv6 address
# (the link-local one a session from the local network comes from) has
# colons of its own, which end the host's name there, and macOS's rsync
# takes no brackets: they name a stand-in, and ssh is told the address.
# ssh looks the key up by that address all the same.
v6 <- grepl(":", host, fixed = TRUE)
at <- function(path) paste0(if (v6) "emaki-person" else host, ":", path)

run <- function(cmd, args, input = NULL) {
  out <- suppressWarnings(system2(cmd, args, stdout = TRUE, stderr = TRUE, input = input))
  code <- attr(out, "status")
  list(out = as.character(out), code = if (is.null(code)) 0L else as.integer(code))
}
root <- run("git", c("rev-parse", "--show-toplevel"))$out[1]
home <- normalizePath("~")
if (!startsWith(root, paste0(home, "/"))) fail("this checkout is not under the home, so it has no place there to match")
rel <- substring(root, nchar(home) + 2)
git <- function(...) run("git", c("-C", q(root), "-c", "core.quotePath=false", ...))

ssh_opts <- c("-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=4")
# HostName expands %-sequences: the address's scope (%en1) is one.
ssh_e <- paste(c("ssh", ssh_opts, if (v6) c("-o", paste0("HostName=", gsub("%", "%%", host, fixed = TRUE)))), collapse = " ")
Sys.setenv(GIT_SSH_COMMAND = ssh_e)
# A script run there by sh, sent on its stdin. A connection that fails
# (255) is tried again: the network may be poor.
there <- function(script) {
  for (i in 1:4) {
    r <- run("ssh", c(ssh_opts, q(host), "sh -s"), input = strsplit(script, "\n", fixed = TRUE)[[1]])
    if (r$code != 255L) return(r)
    Sys.sleep(3 * i)
  }
  said <- paste(tail(r$out, 2), collapse = " ")
  # A way to the person's computer whose key is not known here: trusted
  # once it is checked (docs/remote.md, Trust), or another named.
  if (grepl("Host key verification failed", said, fixed = TRUE)) said <- paste0(said, " Trust this way to it (docs/remote.md, Trust), or name one that is trusted with --to=<host>.")
  fail("could not reach ", host, ": ", said)
}

# What `git status --porcelain` lists, as paths: a rename's two names
# both. A name git puts in quotes is not one this script will copy.
status_paths <- function(lines) {
  lines <- lines[nzchar(lines)]
  p <- substring(lines, 4)
  p <- as.character(unlist(strsplit(p, " -> ", fixed = TRUE)))
  if (any(startsWith(p, "\""))) fail("a file's name has characters this script does not copy: ", paste(p[startsWith(p, "\"")], collapse = ", "))
  unique(p)
}

# Each path's hash as it is on disk here, "-" for none.
hashes_here <- function(paths) {
  out <- setNames(rep("-", length(paths)), paths)
  on <- paths[file.exists(file.path(root, paths)) & !dir.exists(file.path(root, paths))]
  if (length(on)) out[on] <- git("hash-object", "--", q(on))$out
  out
}
# Each path's blob in `rev` here, "-" for none.
blobs_here <- function(paths, rev = "HEAD") {
  out <- setNames(rep("-", length(paths)), paths)
  if (!length(paths)) return(out)
  for (l in git("ls-tree", rev, "--", q(paths))$out) {
    parts <- strsplit(l, "\t", fixed = TRUE)[[1]]
    if (length(parts) == 2 && parts[2] %in% paths) out[parts[2]] <- strsplit(parts[1], " ", fixed = TRUE)[[1]][3]
  }
  out
}
# The same of paths on disk there, in `dir` under its home.
hashes_there <- function(dir, paths) {
  out <- setNames(rep("-", length(paths)), paths)
  if (!length(paths)) return(out)
  r <- there(paste0(
    "cd \"$HOME\"/", q(dir), " || exit 9\n",
    "for p in ", paste(q(paths), collapse = " "), "; do\n",
    "  if [ -f \"$p\" ]; then printf '%s\\t%s\\n' \"$(git hash-object -- \"$p\")\" \"$p\"; else printf -- '-\\t%s\\n' \"$p\"; fi\n",
    "done"
  ))
  if (r$code != 0L) fail("could not read the files there: ", paste(r$out, collapse = " "))
  for (l in r$out) {
    parts <- strsplit(l, "\t", fixed = TRUE)[[1]]
    if (length(parts) == 2 && parts[2] %in% paths) out[parts[2]] <- parts[1]
  }
  out
}

branch <- git("symbolic-ref", "--short", "-q", "HEAD")$out[1]
head <- git("rev-parse", "HEAD")$out[1]
origin <- git("remote", "get-url", "origin")$out[1]
if (is.na(branch)) fail("no branch is checked out here")

# The relaunch there waits for this turn to end, as it does here, on the
# copy of this session's record that the window there keeps
# (`~/.alkaline/emaki/remote/<id>/.claude/sessions/<pid>.json`, or under
# `~/.emaki` for an Emaki there from before the folder moved): without it the
# countdown began when the script ran, and quit a dev build the session
# may be in while the turn was still being written. ` --record <file>`
# for relaunch.sh there, or nothing.
waits_there <- function() {
  record <- NA_character_
  p <- Sys.getpid()
  while (!is.na(p) && p > 1) {
    f <- file.path(home, ".claude", "sessions", paste0(p, ".json"))
    if (file.exists(f)) {
      record <- f
      break
    }
    p <- suppressWarnings(as.integer(trimws(run("ps", c("-o", "ppid=", "-p", p))$out[1])))
  }
  if (!is.na(record)) {
    text <- paste(readLines(record, warn = FALSE), collapse = "")
    sid <- sub(".*\"([^\"]+)\"$", "\\1", regmatches(text, regexpr("\"sessionId\" *: *\"[^\"]+\"", text)))
    if (length(sid) == 1) {
      r <- there(paste0("for f in \"$HOME\"/.alkaline/emaki/remote/*/.claude/sessions/", basename(record), " \"$HOME\"/.emaki/remote/*/.claude/sessions/", basename(record), "; do grep -q ", q(sid), " \"$f\" 2>/dev/null && { echo \"$f\"; break; }; done"))
      if (length(r$out) && nzchar(r$out[1])) return(paste(" --record", q(r$out[1])))
    }
  }
  say("The window there keeps no copy of this turn's record: the relaunch counts from now.")
  ""
}

# ---------------------------------------------------------------- --release

# The end of a release made from here (docs/release.md, steps 8 and 9, and
# docs/remote.md): the published image for that computer's architecture
# checked as Gatekeeper will, the app put in /Applications there beside the
# old and swapped in by a rename (the installed Emaki may be running), the
# dev build's compiled files there deleted (the checkout's target/, a folder
# of its own), and once the turn is over the dev build quit and the
# installed app opened.
if (has("--release")) {
  v <- sub('^version = "(.*)"$', "\\1", grep('^version = "', readLines(file.path(root, "Cargo.toml")), value = TRUE)[1])
  st <- run("gh", c("release", "view", paste0("v", v), "--repo", "alkaline-software/emaki", "--json", "isDraft", "-q", ".isDraft"))
  if (!identical(st$out[1], "false")) fail("v", v, " is not published (docs/release.md step 7)")
  arch <- there("uname -m")$out[1]
  asset <- if (identical(arch, "arm64")) "Emaki-mac-arm64.dmg" else "Emaki-mac-x64.dmg"
  tmp <- tempfile("emaki-release-")
  dir.create(tmp)
  d <- run("gh", c("release", "download", paste0("v", v), "--repo", "alkaline-software/emaki", "--pattern", asset, "--dir", q(tmp)))
  if (d$code != 0L) fail("could not download ", asset, ": ", paste(d$out, collapse = " "))
  r <- run("rsync", c("-z", "-e", q(ssh_e), q(file.path(tmp, asset)), q(at(paste0("Library/Caches/", asset)))))
  unlink(tmp, recursive = TRUE)
  if (r$code != 0L) fail("the image did not arrive there: ", paste(tail(r$out, 2), collapse = " "))
  r <- there(paste0(
    "set -e\n",
    "img=\"$HOME/Library/Caches/", asset, "\"\n",
    "spctl -a -t open --context context:primary-signature -v \"$img\" 2>&1 | grep -q 'Notarized Developer ID' || { echo 'the image is not notarized'; exit 4; }\n",
    "vol=$(hdiutil attach -nobrowse \"$img\" | awk -F '\\t' '/\\/Volumes\\// { print $NF; exit }')\n",
    "rm -rf /Applications/Emaki.app.new\n",
    "ditto \"$vol/Emaki.app\" /Applications/Emaki.app.new\n",
    "hdiutil detach -quiet \"$vol\"\n",
    "rm -f \"$img\"\n",
    # As scripts/release-install.sh: the files of a copy that runs are kept.
    "kept=\"$HOME/Library/Caches/Emaki-replaced.noindex\"\n",
    "ps -axo command= | grep -q '^/Applications/Emaki.app/Contents/MacOS/' || rm -rf \"$kept\"\n",
    "mkdir -p \"$kept\"\n",
    "[ -d /Applications/Emaki.app ] && mv /Applications/Emaki.app \"$kept/$(date +%Y%m%d%H%M%S).app\"\n",
    "mv /Applications/Emaki.app.new /Applications/Emaki.app\n",
    "ps -axo command= | grep -q '^/Applications/Emaki.app/Contents/MacOS/' || rm -rf \"$kept\"\n",
    "spctl -a -vv /Applications/Emaki.app 2>&1 | grep -q 'Notarized Developer ID' || { echo 'the installed app is not notarized'; exit 4; }\n",
    "/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' /Applications/Emaki.app/Contents/Info.plist\n"
  ))
  if (r$code != 0L) fail("could not install it there: ", paste(r$out, collapse = " "))
  say("Installed there: Emaki ", tail(r$out, 1), ".")
  # What was compiled there, all of it rebuilt from the source: the
  # checkout's target/ (the dev build sent there and its bundle) and a
  # build folder of its own. A running dev build keeps the files it has
  # open, and is quit after the turn.
  r <- there(paste0(
    "cd \"$HOME\"/", q(rel), " 2>/dev/null && rm -rf target dist\n",
    "rm -rf \"$HOME/Library/Caches/emaki-dev\"\n",
    "echo done"
  ))
  if (r$code != 0L) fail("could not delete the compiled files there: ", paste(r$out, collapse = " "))
  say("The dev build's files there are deleted.")
  waits <- waits_there()
  r <- there(paste0("cd \"$HOME\"/", q(rel), " && scripts/relaunch.sh --installed", waits))
  say(paste(r$out, collapse = " "))
  quit(status = 0)
}

# ---------------------------------------------------------------- --commit

if (has("--commit")) {
  me <- sub("\\..*$", "", Sys.info()[["nodename"]])
  ref <- paste0("refs/remotes/", me, "/", branch)
  # Pushed from here already, the branch's place on its remote is known
  # here: the checkout there is told it too, or it counts this commit as
  # one to push until it next fetches.
  upstream <- git("rev-parse", "--symbolic-full-name", q(paste0(branch, "@{upstream}")))$out[1]
  on_remote <- !is.na(upstream) && startsWith(upstream, "refs/remotes/") && identical(git("rev-parse", q(upstream))$out[1], head)
  pushed <- git("push", "-q", q(at(rel)), q(paste0("HEAD:", ref)))
  if (pushed$code != 0L) fail("could not send the commit there: ", paste(pushed$out, collapse = " "))
  r <- there(paste0(
    "cd \"$HOME\"/", q(rel), " || exit 9\n",
    "ref=", q(ref), "\n",
    "[ \"$(git symbolic-ref --short -q HEAD)\" = ", q(branch), " ] || { echo 'other branch'; exit 3; }\n",
    # Each file the commit changes, or that is changed there: as the
    # commit has it already (sent), as the checkout's last commit has it
    # (never touched there: the fast-forward brings it), or the person's,
    # which stops it. The sent ones are staged as the commit has them, so
    # the fast-forward writes over none of them. One as this script last
    # sent it and changed since here is this script's too: it is written
    # as the commit has it first (`$t.ours`), never taken for the person's.
    "t=\"${TMPDIR:-/tmp}/emaki-commit-$$\"; : > \"$t.sent\"; : > \"$t.bad\"; : > \"$t.ours\"\n",
    "m=$(git rev-parse --git-path emaki-sent)\n",
    "{ git -c core.quotePath=false diff --no-renames --name-only HEAD \"$ref\"; git -c core.quotePath=false status --porcelain=v1 --untracked-files=all | cut -c4- | sed 's/.* -> //'; } | sort -u | while IFS= read -r p; do\n",
    "  w=-; [ -f \"$p\" ] && w=$(git hash-object -- \"$p\")\n",
    "  c=$(git rev-parse -q --verify \"$ref:$p\" 2>/dev/null || echo -)\n",
    "  h=$(git rev-parse -q --verify \"HEAD:$p\" 2>/dev/null || echo -)\n",
    "  i=$(git ls-files -s -- \"$p\" | cut -d' ' -f2); [ -n \"$i\" ] || i=-\n",
    "  s=-; [ -f \"$m\" ] && s=$(awk -F '\\t' -v p=\"$p\" '$2 == p { print $1 }' \"$m\" | tail -n 1); [ -n \"$s\" ] || s=-\n",
    "  if [ \"$w\" = \"$c\" ]; then printf '%s\\n' \"$p\" >> \"$t.sent\"\n",
    "  elif [ \"$w\" = \"$h\" ] && [ \"$i\" = \"$h\" ]; then :\n",
    "  elif [ \"$s\" != - ] && [ \"$w\" = \"$s\" ]; then printf '%s\\t%s\\n' \"$c\" \"$p\" >> \"$t.ours\"\n",
    "  else printf '%s\\n' \"$p\" >> \"$t.bad\"; fi\n",
    "done\n",
    "if [ -s \"$t.bad\" ]; then sed 's/^/differs /' \"$t.bad\"; rm -f \"$t.sent\" \"$t.bad\" \"$t.ours\"; exit 4; fi\n",
    "while IFS=\"$(printf '\\t')\" read -r c p; do\n",
    "  if [ \"$c\" = - ]; then rm -f -- \"$p\"; else git checkout -q \"$ref\" -- \"$p\" || exit 5; fi\n",
    "done < \"$t.ours\"\n",
    "if [ -s \"$t.sent\" ] && ! git reset -q \"$ref\" --pathspec-from-file=\"$t.sent\"; then rm -f \"$t.sent\" \"$t.bad\"; exit 5; fi\n",
    "if ! git merge --ff-only -q \"$ref\"; then [ -s \"$t.sent\" ] && git reset -q HEAD --pathspec-from-file=\"$t.sent\"; rm -f \"$t.sent\" \"$t.bad\"; exit 5; fi\n",
    "rm -f \"$t.sent\" \"$t.bad\" \"$t.ours\"\n",
    if (on_remote) paste0("git update-ref ", q(upstream), " ", q(head), "\n") else "",
    "f=$(git rev-parse --git-path emaki-sent)\n",
    "if [ -f \"$f\" ]; then\n",
    "  while IFS=\"$(printf '\\t')\" read -r h p; do\n",
    "    w=-; [ -f \"$p\" ] && w=$(git hash-object -- \"$p\")\n",
    "    c=$(git rev-parse -q --verify \"HEAD:$p\" 2>/dev/null || echo -)\n",
    "    [ \"$w\" = \"$c\" ] || printf '%s\\t%s\\n' \"$h\" \"$p\"\n",
    "  done < \"$f\" > \"$f.new\" && mv \"$f.new\" \"$f\"\n",
    "fi\n",
    "git rev-parse HEAD"
  ))
  if (r$code == 3L) fail("the checkout there is on another branch: the commit is there as ", ref, ", and nothing else changed")
  if (r$code == 4L) fail("files there were changed there, not by this script, so its branch was left where it was (the commit is there as ", ref, "): ", paste(sub("^differs ", "", grep("^differs ", r$out, value = TRUE)), collapse = ", "))
  if (r$code != 0L) fail("could not move the branch there: ", paste(r$out, collapse = " "))
  say("The checkout there is on ", substr(tail(r$out, 1), 1, 7), ", as here, and clean of what was sent.")
  quit(status = 0)
}

# ------------------------------------------------------------- the checkout

state <- there(paste0(
  "cd \"$HOME\"/", q(rel), " 2>/dev/null && git rev-parse --show-toplevel >/dev/null 2>&1 || { echo none; exit 0; }\n",
  "echo \"origin=$(git remote get-url origin 2>/dev/null)\"\n",
  "echo \"branch=$(git symbolic-ref --short -q HEAD)\"\n",
  "echo \"head=$(git rev-parse HEAD)\"\n",
  "git -c core.quotePath=false status --porcelain=v1 --untracked-files=all | sed 's/^/s=/'\n",
  "f=$(git rev-parse --git-path emaki-sent); [ -f \"$f\" ] && sed 's/^/m=/' \"$f\"\n",
  "exit 0"
))
if (state$code != 0L) fail("could not ask the checkout there: ", paste(state$out, collapse = " "))
field <- function(k) {
  v <- grep(paste0("^", k, "="), state$out, value = TRUE)
  substring(v, nchar(k) + 2)
}
why_not <- if (identical(state$out[1], "none")) {
  "there is no checkout of it there"
} else if (!identical(field("origin")[1], origin)) {
  "the folder there is another repository"
} else if (!identical(field("branch")[1], branch)) {
  paste0("the checkout there is on ", field("branch")[1], ", not ", branch)
} else if (!identical(field("head")[1], head)) {
  "the checkout there is at another commit (after a commit here: --commit)"
} else {
  NA_character_
}
folder <- has("--folder") || !is.na(why_not)
if (folder && !has("--folder")) say("Building in a folder of its own there: ", why_not, ".")

if (!folder) {
  ours <- status_paths(git("status", "--porcelain=v1", "--untracked-files=all")$out)
  theirs <- status_paths(field("s"))
  sent_lines <- strsplit(field("m"), "\t", fixed = TRUE)
  sent <- setNames(vapply(sent_lines, `[`, "", 1), vapply(sent_lines, `[`, "", 2))
  paths <- unique(c(ours, theirs, names(sent)))
  if (any(grepl("[\t\n]", paths))) fail("a file's name has a tab or a line break, which this script does not copy")
  want <- hashes_here(paths)
  base <- blobs_here(paths)
  now <- hashes_there(rel, paths)
  last <- setNames(sent[paths], paths)
  # Whose each file there is: as wanted already, the commit's or what
  # was sent (ours to write), or the person's.
  same <- now == want
  ok <- same | now == base | (!is.na(last) & now == last)
  if (any(!ok)) {
    fail("Nothing was sent. These files on ", host, " were changed there, not by this script: ",
         paste(paths[!ok], collapse = ", "), ". Commit or put them back there, or build in a folder of its own: --folder.")
  }
  write <- paths[!same & want != "-"]
  gone <- paths[!same & want == "-"]
  if (length(write)) {
    list <- tempfile()
    writeLines(write, list)
    r <- run("rsync", c("-rlpc", paste0("--files-from=", q(list)), "-e", q(ssh_e), q(paste0(root, "/")), q(at(paste0(rel, "/")))))
    if (r$code != 0L) fail("the files did not all arrive: ", paste(tail(r$out, 3), collapse = " "), ". Run it again.")
  }
  if (length(gone)) {
    r <- there(paste0("cd \"$HOME\"/", q(rel), " || exit 9\nrm -f -- ", paste(q(gone), collapse = " ")))
    if (r$code != 0L) fail("could not remove ", paste(gone, collapse = ", "), " there")
  }
  arrived <- hashes_there(rel, paths)
  if (any(arrived != want)) fail("these files are not there as they are here: ", paste(paths[arrived != want], collapse = ", "), ". Run it again.")
  # What was sent, for the next run: each file that differs from the
  # commit, as it is now.
  keep <- paths[want != base]
  r <- there(paste0(
    "cd \"$HOME\"/", q(rel), " || exit 9\n",
    "f=$(git rev-parse --git-path emaki-sent)\n",
    if (length(keep)) paste0("cat > \"$f\" <<'EMAKI_SENT'\n", paste(want[keep], keep, sep = "\t", collapse = "\n"), "\nEMAKI_SENT") else "rm -f \"$f\""
  ))
  if (r$code != 0L) fail("could not keep the list of what was sent there")
  say("Sent ", length(write), " file(s), removed ", length(gone), "; the checkout there matches here.")
  dir <- rel
} else {
  # A folder of its own: the repository's files, as git lists them, made
  # the same there; what was built there is kept.
  dir <- "Library/Caches/emaki-dev/emaki"
  files <- git("ls-files", "-co", "--exclude-standard")$out
  files <- files[file.exists(file.path(root, files)) & !dir.exists(file.path(root, files))]
  list <- tempfile()
  writeLines(files, list)
  r <- there(paste0("mkdir -p \"$HOME\"/", q(dir)))
  if (r$code != 0L) fail("could not make the folder there")
  r <- run("rsync", c("-rlpc", paste0("--files-from=", q(list)), "-e", q(ssh_e), q(paste0(root, "/")), q(at(paste0(dir, "/")))))
  if (r$code != 0L) fail("the files did not all arrive: ", paste(tail(r$out, 3), collapse = " "), ". Run it again.")
  # What is there and no longer here goes, but what was built.
  r <- there(paste0("cd \"$HOME\"/", q(dir), " || exit 9\nfind . -path ./target -prune -o -type f -print | sed 's|^\\./||'"))
  extra <- setdiff(r$out, files)
  if (length(extra)) there(paste0("cd \"$HOME\"/", q(dir), " || exit 9\nrm -f -- ", paste(q(extra), collapse = " ")))
  say("The folder there matches here (", length(files), " files).")
}

if (has("--send")) quit(status = 0)

# ------------------------------------------------------------- build, relaunch

# Built here without its debugging information, in a folder of its own
# so the build here keeps its cache: with it the program is 340 MB, and
# it crosses the network at every build.
b <- run("cargo", c("build", "--manifest-path", q(file.path(root, "Cargo.toml")), "-p", "emaki-app", "--target-dir", q(file.path(root, "target/air")), "--config", "profile.dev.debug=0"))
if (b$code != 0L) fail("the build here failed:\n", paste(tail(b$out, 20), collapse = "\n"))
say(grep("Finished", b$out, value = TRUE)[1])
bin <- file.path(root, "target/air/debug/Emaki")
r <- there(paste0("mkdir -p \"$HOME\"/", q(dir), "/target/debug"))
if (r$code != 0L) fail("could not make the build's folder there")
# Written beside the one there and moved in, and only what changed sent
# (rsync's own way, checked by its sums), compressed.
r <- run("rsync", c("-z", "--partial", "-e", q(ssh_e), q(bin), q(at(paste0(dir, "/target/debug/Emaki")))))
if (r$code != 0L) fail("the app did not arrive there: ", paste(tail(r$out, 3), collapse = " "), ". Run it again.")
say("The app is there.")
waits <- waits_there()
r <- there(paste0("cd \"$HOME\"/", q(dir), " && scripts/relaunch.sh", waits))
say(paste(r$out, collapse = " "))
