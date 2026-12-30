# Runs inside the Windows virtual machine: the core's tests and the two
# installers, as release.yml's Windows jobs make them, from a source archive.
# scripts/release-windows.R on the Mac sends it here, starts it and brings
# the files back. Everything it writes is under C:\build but the Rust
# toolchain and vpk, which are where rustup and dotnet keep them. What was
# compiled stays in C:\build\<name>\target for the next run to go on from.
# ASCII only: Windows PowerShell reads a script without a mark as the
# system's own code page, Chinese on this machine.
param(
  [string]$Name = "emaki",
  [string]$Chips = "arm64,x64",
  [switch]$NoTests
)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$root = "C:\build\$Name"
$src = "$root\src"
$out = "$root\out"
$triples = @{ arm64 = "aarch64-pc-windows-msvc"; x64 = "x86_64-pc-windows-msvc" }

# One step: what it is, how long it took, and a stop where it fails.
function Step([string]$what, [scriptblock]$do) {
  Write-Output "== $what"
  $clock = [Diagnostics.Stopwatch]::StartNew()
  $global:LASTEXITCODE = 0
  & $do
  if ($LASTEXITCODE -ne 0) { Write-Output "== FAILED ($LASTEXITCODE): $what"; exit 1 }
  Write-Output ("== done in {0:n1} min: {1}" -f $clock.Elapsed.TotalMinutes, $what)
}

$env:CARGO_HOME = "C:\build\cargo"
$env:CARGO_TERM_COLOR = "never"
$env:CARGO_INCREMENTAL = "0"
$env:CARGO_TARGET_DIR = "$root\target"
$env:DOTNET_ROOT = "$env:USERPROFILE\.dotnet"
$env:DOTNET_CLI_TELEMETRY_OPTOUT = "1"
# ring's C is compiled by clang on ARM, and LLVM's installer puts nothing
# on the path.
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:DOTNET_ROOT;$env:DOTNET_ROOT\tools;$env:Path;$env:ProgramFiles\LLVM\bin"
foreach ($tool in "rustup.exe", "dotnet.exe", "clang.exe") {
  if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { Write-Output "== FAILED: no $tool here (docs/release.md, Windows on this Mac)"; exit 1 }
}

Step "source" {
  foreach ($old in $src, $out, "$root\tmp", "$root\home") { if (Test-Path $old) { Remove-Item $old -Recurse -Force } }
  New-Item -ItemType Directory -Force $src, $out, "$root\tmp", "$root\home" | Out-Null
  # -m: each file is as new as this run, so cargo builds it again over
  # what an earlier run left.
  & "$env:SystemRoot\System32\tar.exe" -xmzf "$root\in\source.tar.gz" -C $src
}
$env:TEMP = "$root\tmp"; $env:TMP = "$root\tmp"
Set-Location $src

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches.Groups[1].Value
$rust = (Select-String -Path rust-toolchain.toml -Pattern '^channel = "(.*)"').Matches.Groups[1].Value
# vpk and the crate the app links are one version (docs/platform.md).
$vpk = (Select-String -Path Cargo.lock -Pattern '^name = "velopack"$' -Context 0, 1).Context.PostContext[0] -replace '^version = "(.*)"$', '$1'
Write-Output "version $version, rust $rust, vpk $vpk"

Step "tools" {
  rustup toolchain install $rust --profile minimal --no-self-update --target aarch64-pc-windows-msvc --target x86_64-pc-windows-msvc
  if ($LASTEXITCODE -eq 0 -and -not ((dotnet tool list -g | Out-String) -match "(?m)^vpk\s+$([regex]::Escape($vpk))\s")) {
    dotnet tool update -g vpk --version $vpk
  }
}

# The tests run git and wasmtime's build runs cmake. One the machine does
# not have is fetched once from its maker into C:\build, and only this
# script has it on its path.
function Fetched([string]$tool, [string]$bin, [string]$url, [string]$sum) {
  if (Get-Command "$tool.exe" -ErrorAction SilentlyContinue) { return }
  $dir = "C:\build\tools\" + [IO.Path]::GetFileNameWithoutExtension($url)
  if (-not (Test-Path $dir)) {
    Step "fetch $tool" {
      $zip = "$root\tmp\$tool.zip"; $new = "$root\tmp\$tool"
      & "$env:SystemRoot\System32\curl.exe" -sSfL --retry 5 -o $zip $url
      if ($LASTEXITCODE -ne 0) { return }
      if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $sum) { throw "$url is not the file named here" }
      New-Item -ItemType Directory -Force $new, "C:\build\tools" | Out-Null
      & "$env:SystemRoot\System32\tar.exe" -xf $zip -C $new
      if ($LASTEXITCODE -eq 0) { Move-Item $new $dir }
    }
  }
  $env:Path = "$dir\$bin;$env:Path"
}
Fetched "git" "cmd" "https://github.com/git-for-windows/git/releases/download/v2.56.1.windows.2/MinGit-2.56.1.2-arm64.zip" "84AE1D8B39131A6AD363004A3681CC9FA7490CE8EB82BC4F956FA047A2701CAF"
Fetched "cmake" "cmake-4.5.2-windows-arm64\bin" "https://github.com/Kitware/CMake/releases/download/v4.5.2/cmake-4.5.2-windows-arm64.zip" "696FD67EF8458FA2884E2F04062045D042BE4CD6EFF7340BB1103DDA5CDECA81"

foreach ($chip in $Chips -split ",") {
  $triple = $triples[$chip]
  $rid = "win-$chip"

  if (-not $NoTests) {
    # Never the person's own folders. Windows on ARM runs the x64 tests
    # emulated.
    $env:EMAKI_HOME = "$root\home\emaki"
    $env:CLAUDE_CONFIG_DIR = "$root\home\claude"
    $env:CODEX_HOME = "$root\home\codex"
    Step "tests, $chip" { cargo test -p emaki-core --locked --target $triple }
    Remove-Item Env:EMAKI_HOME, Env:CLAUDE_CONFIG_DIR, Env:CODEX_HOME
  }

  Step "build, $chip" { cargo build --release --locked -p emaki-app --target $triple }

  Step "package, $chip" {
    New-Item -ItemType Directory -Force "pack\$rid" | Out-Null
    Copy-Item "$root\target\$triple\release\Emaki.exe" "pack\$rid\"
    vpk pack --packId AlkalineSoftware.Emaki --packVersion $version --packDir "pack\$rid" --mainExe Emaki.exe `
      --packTitle Emaki --packAuthors "Alkaline Software" `
      --icon crates/emaki-app/assets/icon/icon.ico `
      --splashImage scripts/splash/splash.png --splashProgressColor "#5061B3" `
      --channel $rid --runtime $rid --noPortable `
      --outputDir "velopack\$rid"
    if ($LASTEXITCODE -eq 0) {
      Move-Item "velopack\$rid\*-Setup.exe" "$out\Emaki-windows-$chip-setup.exe"
      Move-Item "velopack\$rid\*.nupkg", "velopack\$rid\releases.*.json" $out
    }
  }
}
Get-ChildItem $out | ForEach-Object { "{0,12} {1}" -f $_.Length, $_.Name }
Write-Output "== all done, $version"
