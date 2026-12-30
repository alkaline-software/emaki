#!/usr/bin/env Rscript
# The virtual machines a release is built and tried in, emptied at the end
# of one, so what it left there does not stay on this Mac's disk
# (docs/release.md, Delete the compiled files). scripts/release-clean.sh
# runs it. The same script is in every product, and any product's release
# empties every machine, whoever left things there.
#
#   Rscript scripts/vm-clean.R            each machine used since it was last emptied
#   Rscript scripts/vm-clean.R --force    each machine, used or not
#   Rscript scripts/vm-clean.R "Ubuntu 26"    that one alone
#
# The machines are there for this work alone, so what goes is everything a
# person or a build put there: the files on the desktop, in the downloads
# and beside them in the home folder, the builds, the trash, the system's
# old updates and restore points, the machine's snapshots. What stays is
# the system, the installed app (the next release is tried as its update)
# and what the next build would fetch again: the toolchains, the roots
# packages are made in, the downloaded crates. Then the freed blocks are
# given back to the Mac.
#
# A machine is started for it, one at a time, and left as it was found. One
# with a build in it is left alone. A folder of the Mac's shared with a
# machine is never touched: only the machine's own disk is, and no link is
# followed.

machines <- c("Windows 11", "Ubuntu 26")

args <- commandArgs(TRUE)
force <- "--force" %in% args
named <- setdiff(args, "--force")
if (!all(named %in% machines)) stop("vm-clean: the machines are ", paste(machines, collapse = ", "), call. = FALSE)
if (length(named)) machines <- named
say <- function(...) cat("vm-clean: ", ..., "\n", sep = "")
vmpal <- "/Applications/VMPal.app/Contents/Helpers/VMPalMachine.app/Contents/MacOS/VMPalMachine"
if (!file.exists(vmpal)) {
  say("no VMPal on this computer, so no machine to empty")
  quit(status = 0)
}
vm <- function(...) {
  out <- suppressWarnings(system2(vmpal, shQuote(c("--cli", ...)), stdout = TRUE, stderr = TRUE))
  code <- attr(out, "status")
  list(out = as.character(out), code = if (is.null(code)) 0L else as.integer(code))
}

# What VMPal says of a machine, or NULL with none of that name. The first of
# each name in the line is the machine's own; its snapshots come after.
about <- function(name) {
  got <- vm("snapshots", name, "--json")
  if (got$code != 0L) return(NULL)
  line <- paste(got$out, collapse = "")
  one <- function(key) sub(sprintf('^.*?"%s":"?([^",}]*).*$', key), "\\1", line, perl = TRUE)
  shots <- regmatches(line, gregexpr('"id":"[^"]*","name":"[^"]*","sizeGB"', line))[[1]]
  list(id = one("id"), state = one("state"), guest = one("guest"), path = one("path"), used = as.numeric(one("diskUsedGB")),
       snapshots = sub('^"id":"([^"]*)".*$', "\\1", shots))
}

# A release's build in a machine, from any product's folder: the machines
# are its own until it ends, and its own last step empties them.
builds <- grep("scripts/release-(vm\\.sh|windows\\.R|linux\\.sh)", system2("ps", c("-axo", "command="), stdout = TRUE), value = TRUE)
if (length(builds)) {
  say("a release is being built in a machine, and its own end empties them: ", builds[1])
  quit(status = 0)
}

# When a machine's disk was last written, kept from the last time it was
# emptied: one nobody has started since has nothing new in it.
marks <- path.expand("~/Library/Caches/alkaline-vm-clean")
dir.create(marks, recursive = TRUE, showWarnings = FALSE)
written <- function(m) format(max(as.numeric(file.mtime(Sys.glob(file.path(m$path, "disk.*"))))), digits = 15)

linux <- r"---(
pgrep -x 'cargo|rustc|cargo-packager' > /dev/null && exit 75
H=$(getent passwd 1000 | cut -d: -f6)
[ -n "$H" ] && [ -d "$H" ] || { echo "no home folder"; exit 1; }
own="Desktop Documents Downloads Music Pictures Public Templates Videos"
for f in "$H"/*; do
  case " $own snap build " in *" ${f##*/} "*) ;; *) rm -rf --one-file-system -- "$f" ;; esac
done
for d in $own; do
  [ -L "$H/$d" ] || [ ! -d "$H/$d" ] || find "$H/$d" -xdev -mindepth 1 -delete
done
for f in "$H"/build/*; do
  case "${f##*/}" in get|qemu|roots|work) ;; *) rm -rf --one-file-system -- "$f" ;; esac
done
for f in "$H"/build/work/*; do
  case "${f##*/}" in cargo|metadata.json|packager-x64) ;; *) rm -rf --one-file-system -- "$f" ;; esac
done
rm -rf --one-file-system "$H"/.local/share/Trash/* "$H/.cargo/registry" "$H/.cargo/git" \
  "$H/.cache/.cargo-packager" "$H/build/work/cargo/registry/src" "$H/build/work/cargo/git/checkouts"
# The agents' command lines keep every version they had; the one in use stays.
keep() {
  [ -e "$1" ] || return 0
  used=$(readlink -f "$1")
  for f in "$2"/*; do [ "$f" = "$used" ] || rm -rf --one-file-system -- "$f"; done
}
keep "$H/.local/bin/claude" "$H/.local/share/claude/versions"
keep "$H/.codex/packages/standalone/current" "$H/.codex/packages/standalone/releases"
export DEBIAN_FRONTEND=noninteractive
apt-get -qq -y -o DPkg::Lock::Timeout=120 autoremove --purge > /dev/null 2>&1 || echo "apt could not take the old packages away"
apt-get clean
snap list --all 2> /dev/null | awk '/disabled/ { print $1, $3 }' | while read -r name rev; do snap remove "$name" --revision="$rev" > /dev/null 2>&1; done
rm -f /var/lib/snapd/cache/*
journalctl --vacuum-size=10M > /dev/null 2>&1
sync
fstrim /
)---"

# Single quotes alone, and ASCII: it goes there as one argument. rd takes a
# link away and leaves what it points at.
windows <- r"---(
$ErrorActionPreference = 'SilentlyContinue'
$ProgressPreference = 'SilentlyContinue'
if (Get-Process cargo, rustc, vpk) { exit 75 }
$u = $env:USERPROFILE
if (-not $u -or -not (Test-Path -LiteralPath $u)) { 'no home folder'; exit 1 }
function Gone($items) {
  foreach ($i in $items) {
    if (-not $i -or $i.Name -eq 'desktop.ini') { continue }
    if ($i.PSIsContainer) { cmd.exe /c ('rd /s /q ' + [char]34 + '\\?\' + $i.FullName + [char]34) 2>&1 | Out-Null } else { Remove-Item -LiteralPath $i.FullName -Force }
  }
}
$own = 'Desktop', 'Documents', 'Downloads', 'Music', 'Pictures', 'Videos'
$system = 'Contacts', 'Favorites', 'Links', 'OneDrive', 'Saved Games', 'Searches', 'vgpusvp.log'
Gone (Get-ChildItem -LiteralPath $u | Where-Object { $_.Name -notin ($own + $system) -and $_.Name -notlike '.*' })
foreach ($d in $own) {
  $at = Get-Item -LiteralPath (Join-Path $u $d)
  if ($at -and -not ($at.Attributes -band [IO.FileAttributes]::ReparsePoint)) { Gone (Get-ChildItem -LiteralPath $at.FullName | Where-Object { $_.Name -notlike '*.lnk' }) }
}
Gone (Get-ChildItem -LiteralPath 'C:\build' | Where-Object { $_.Name -notin 'cargo', 'tools' })
Gone (Get-Item -LiteralPath 'C:\build\cargo\registry\src', 'C:\build\cargo\git\checkouts', (Join-Path $u '.cargo\registry'), (Join-Path $u '.cargo\git'))
Gone (Get-ChildItem -LiteralPath (Join-Path $u 'AppData\Local\Temp') -Force)
Gone (Get-ChildItem -LiteralPath 'C:\Windows\Temp' -Force)
Clear-RecycleBin -Force
Delete-DeliveryOptimizationCache -Force *> $null
vssadmin.exe delete shadows /for=C: /all /quiet | Out-Null
# What an update replaced is kept beside it until this. It takes minutes,
# so once for each build of Windows.
$v = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
$build = '{0}.{1}' -f $v.CurrentBuild, $v.UBR
$mark = 'C:\build\tools\updates-cleaned.txt'
if ((Get-Content -LiteralPath $mark) -ne $build) {
  dism.exe /Online /English /Cleanup-Image /StartComponentCleanup /ResetBase | Out-Null
  if ($LASTEXITCODE -eq 0) {
    New-Item -ItemType Directory -Force 'C:\build\tools' | Out-Null
    Set-Content -LiteralPath $mark -Value $build
  } else { 'the old updates stay for now (dism ' + $LASTEXITCODE + ')' }
}
Optimize-Volume -DriveLetter C -ReTrim
exit 0
)---"

failed <- FALSE
# A snapshot holds the blocks its machine has let go of, so it goes too.
drop <- function(name, m) {
  for (s in m$snapshots) {
    if (vm("delete-snapshot", m$id, s)$code == 0L) say(name, ": a snapshot deleted") else {
      say(name, ": a snapshot could not be deleted")
      failed <<- TRUE
    }
  }
}
for (name in machines) {
  m <- about(name)
  if (is.null(m)) {
    say("no machine named ", name)
    next
  }
  mark <- file.path(marks, m$id)
  if (!force && m$state == "stopped" && file.exists(mark) && identical(readLines(mark), written(m))) {
    say(name, " has not run since it was last emptied")
    drop(name, m)
    next
  }
  was <- m$state
  say("emptying ", name)
  if (was != "running") vm("start", m$id, "--background")
  up <- vm("wait", m$id, "--timeout", "10m")
  if (up$code == 0L) {
    r <- if (m$guest == "windows") {
      vm("exec", m$id, "--admin", "--timeout", "1h", "--", "powershell.exe", "-NoProfile", "-Command", windows)
    } else {
      vm("exec", m$id, "--admin", "--timeout", "1h", "--", "/bin/sh", "-c", linux)
    }
  } else r <- up
  if (was == "stopped") {
    if (vm("stop", m$id)$code != 0L) {
      say(name, " did not shut down")
      failed <- TRUE
    }
  } else if (was == "suspended") vm("suspend", m$id) else if (was == "paused") vm("pause", m$id)
  said <- r$out[nzchar(trimws(r$out))]
  if (length(said)) say(name, ": ", paste(tail(said, 5), collapse = "\n  "))
  if (r$code == 75L) {
    say(name, " has a build in it, and is left alone")
    next
  }
  if (r$code != 0L) {
    say(name, " could not be emptied (", r$code, ")")
    failed <- TRUE
    next
  }
  drop(name, m)
  before <- m$used
  m <- about(name)
  if (m$state == "stopped") writeLines(written(m), mark)
  say(sprintf("%s took %.1f GB, takes %.1f GB now", name, before, m$used))
}
if (failed) quit(status = 1)
