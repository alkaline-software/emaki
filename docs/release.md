# Releasing Emaki

What to run, in order, to cut a release, and what to do when a step fails. `docs/platform.md` (CI and releases) says how the pieces fit.

## What a release is

A `v*` tag names the commit, and everything on the release is built, tested, tried and published from the signer's Mac: the Mac's images on it, Windows' and Linux's installers in VMPal's machines on it. Nothing waits for GitHub's runners, which are many times slower (a Mac runner has 3 cores and 7 GB, and the last step of a build wants up to 37). `scripts/release-publish.sh` makes the GitHub Release as a draft, with the tag's section of `CHANGELOG.md` as its notes, attaches the twelve files under stable names and publishes it:

| asset | built by | signed |
|---|---|---|
| `Emaki-mac-arm64.dmg` | this Mac | Developer ID, notarized, stapled |
| `Emaki-mac-x64.dmg` | this Mac | Developer ID, notarized, stapled |
| `Emaki-windows-x64-setup.exe` | `Windows 11` machine (Velopack) | Azure Artifact Signing, once its secrets are set; unsigned before |
| `Emaki-windows-arm64-setup.exe` | `Windows 11` machine (Velopack) | the same |
| `AlkalineSoftware.Emaki-<version>-win-<arch>-full.nupkg`, `releases.win-<arch>.json` | `Windows 11` machine (Velopack) | the package and feed a Windows copy updates itself from; the name starts with the pack id |
| `Emaki-linux-x64.AppImage` | `Ubuntu 26` machine | n/a |
| `Emaki-linux-x64.deb` | `Ubuntu 26` machine | n/a |
| `Emaki-linux-arm64.AppImage` | `Ubuntu 26` machine | n/a |
| `Emaki-linux-arm64.deb` | `Ubuntu 26` machine | n/a |

The names never change, so `releases/latest/download/<name>` links stay valid. The Windows feed and package carry the version and are found through the feed, whose own name is stable. The Microsoft Store's `.msix` packages and the snaps are not on the release: `release.yml`, run by hand, makes them and keeps them with its run (`store-win-x64`, `store-win-arm64`, `snap-amd64`, `snap-arm64`) for their stores (see "The Microsoft Store" and "The Snap Store"). CI's own Mac images are ad-hoc signed because the signing secrets are not in the repository (see "Signing in CI"); the notarized ones are built here by `scripts/release-mac.sh` and uploaded over them.

## One-time setup on a Mac

- Rust via rustup, plus the Intel target: `rustup target add x86_64-apple-darwin`.
- `cargo install cargo-packager --version 0.11.8 --locked`, the version `release.yml` pins.
- Xcode or its command line tools (`codesign`, `hdiutil`, `notarytool`, `stapler`).
- The certificate `Developer ID Application: Pingfan Hu (XC2WL5WN7J)` in the login keychain (`security find-identity -v -p codesigning` lists it).
- The notarytool keychain profile `notarytool-profile` (`xcrun notarytool store-credentials notarytool-profile` once, with the Apple ID, an app-specific password and team `XC2WL5WN7J`).
- `gh auth login` with an account that has write access to the repository.
- For the Windows type check in `scripts/release-check.sh`: `brew install mingw-w64` and `rustup target add x86_64-pc-windows-gnu`.
- For the disk-image background only: Python with Pillow and the LXGW WenKai Medium font in `~/Library/Fonts`. The icon needs nothing beyond a Mac (`python3` and `swift` ship with it).

## Each release

### 1. Bump the version

The version lives in one place, `version = "X.Y.Z"` in the workspace's `Cargo.toml`; both crates inherit it. `Cargo.lock` records it too, under `name = "emaki-app"` and `name = "emaki-core"`, and a release is built with `--locked`. Change those two lines by hand, nothing else in the lock, and confirm it builds as it stands:

```
cargo check --locked -p emaki-app
```

Look the API prices up again on the pages `crates/emaki-core/prices.json` names, and bring the file and its `date` up to them: new models, changed prices, and a price announced for a later day under `from`.

### 2. Write the changelog section

What is made and waits for this release is in the studio's list: `Rscript scripts/records.R todo emaki`, run in `standards`, its rows marked `release`.

Add `## vX.Y.Z` to `CHANGELOG.md`, newest first, written for the person installing the app: what changed for them, not which files moved. It is a numbered list, a topic in bold and then one sentence, small fixes gathered under **Fixes**, ten items at most. `scripts/release-notes.sh X.Y.Z` prints exactly what the release page will show.

When a dependency, a face or a set of icons came or went since the last release, `Rscript scripts/licenses.R` writes the notices again (`crates/emaki-app/assets/licenses.txt`); step 3 stops where they are behind.

### 3. Check it before the tag

Commit the bump and the changelog, then:

```
caffeinate -d -t 14400 &             # the display stays on, so the screen stays unlocked
scripts/release-check.sh X.Y.Z
```

The notary credential is out of reach while the screen is locked (see "When something fails"). An agent starts `caffeinate` as a background command of its own , for the four hours a release with a redo can take.

The check holds the commit to everything the tag will be held to: the version in `Cargo.toml`, a changelog section of ten items at most, a notary service that answers to the saved credential (step 5 needs it, an hour later), a lock that builds with `--locked`, a clean tree, every test of the workspace (the core's once more with Windows' one-megabyte stack), the app build, a Windows type check, and the records in `records/` in their columns. Do not tag until it says "ready to tag". It writes down the commit that passed, and `release-publish.sh` publishes no other.

### 4. Push and tag

```
git push origin HEAD                 # the branch
git push origin HEAD:main            # fast-forward main
git tag -a vX.Y.Z -m "Emaki vX.Y.Z"
git push origin refs/tags/vX.Y.Z
```

Nothing starts on GitHub. The tests on Windows and Linux are step 5's, in the machines, before anything is public; one that fails there is a tag redone.

### 5. Build every installer here

From the tagged commit: an installer built before the last fix is one of other code, and `release-publish.sh` refuses an image older than the tag's commit. All of it goes into `dist/`.

**The Mac's two images** are built at once, both chips: the last step of each runs on one core. `release-mac.sh` packages the bundle with cargo-packager, signs it with the Developer ID and the hardened runtime, lays the disk image out through Finder over `scripts/dmg/background.png`, compresses it, signs it, submits it to the notary service, waits, staples and validates:

```
cargo build --release --locked -p emaki-app --target aarch64-apple-darwin --target x86_64-apple-darwin
scripts/release-mac.sh --no-build --notarize --target aarch64-apple-darwin
scripts/release-mac.sh --no-build --notarize --target x86_64-apple-darwin
```

Each run ends with `built dist/Emaki-mac-<arch>.dmg (X.Y.Z, <arch>, signed, notarized)`. Check each run's own exit code and last line, not output piped through `tail`.

**Windows' and Linux's**, one machine after the other:

```
scripts/release-vm.sh "Windows 11" 48 Rscript scripts/release-windows.R vX.Y.Z
scripts/release-vm.sh "Ubuntu 26" 48 scripts/release-linux.sh X.Y.Z --clean
```

`release-vm.sh` shuts down whatever machine runs, gives the one named 48 GB for as long as its command takes, then shuts it down and gives it its 16 GB back, whatever came of the command. The Mac has 64 GB and is the person's for their day, so a machine never keeps the 48 and the two never run at once (the owner's decision, December 30, 2026). How each works, and what it was measured to take, is under Windows on this Mac and The Linux packages, below. Leave the Mac's own build until a machine's is done where both would want the memory.

### 6. Install and run it on Windows and Linux

Before anything is public, the installers in `dist/` are installed and opened on the other systems, in VMPal's machines on this Mac (`Windows 11` and `Ubuntu 26`, both ARM), since nothing else installs the packages a person downloads. A machine is started for it (`vmpal start`) and shut down after. Ubuntu's sign-in is the person's to type where VMPal's saved password no longer works.

- **Windows**: copy `Emaki-windows-arm64-setup.exe` and `Emaki-windows-x64-setup.exe` (which Windows on ARM runs emulated) into the VM, run each, and see the splash and then the window open; the app is under `%LOCALAPPDATA%\AlkalineSoftware.Emaki`, and an older one there is updated in place. A file copied in by VMPal has no mark of a download, so first give it the one a browser gives (`Set-Content <file> -Stream Zone.Identifier -Value "[ZoneTransfer]`r`nZoneId=3"`) and look at what Windows shows first: without Artifact Signing (see "Signing on Windows") SmartScreen stops it with "Windows protected your PC" and an unknown publisher.
- **Linux**: install the `.deb` with `sudo apt install ./Emaki-linux-arm64.deb` and open Emaki from the app grid; make the AppImage executable and run it. Both must open the window with no error in a terminal started beside them; the AppImage's `xkbcommon: ERROR ... unrecognized keysym` lines are its own older keyboard library reading the system's Compose file, and are not ours. The x64 Linux packages have no machine here to be tried on: their contents are compared with the last release's.
- In each, the window opens on the home page, the sidebar lists the agents' sessions, a session opens, a file opens from the files panel, and the terminal panel runs a shell. A VM with no sessions gets one: a short transcript in `~/.claude/projects/<the folder's path, each character but a letter or digit made a dash>/<id>.jsonl` shows in the sidebar while the app runs. Then close the window and open it again twice: it comes back where it was. On Windows, drag it somewhere else and close it at once: it opens where it was dropped. On Linux the close button is the one the window draws (GNOME draws none): resize the window, close it at once, and `~/.alkaline/emaki/state/ui.json` is written at that moment with the new size. It opens at its first size all the same, a known issue (`docs/window.md`, What the window remembers), not a reason to stop.

A package that does not install or open is a reason to stop: fix it, then redo the release from step 3 ("Redoing a release under the same tag").

### 7. Put them on the release and publish it

```
scripts/release-publish.sh X.Y.Z
```

It refuses unless `release-check.sh` passed on the tag's commit, all twelve files are in `dist/`, and both Mac images are notarized, stapled and newer than that commit. Then it uploads them to a draft, holds each to the checksum GitHub has for it, and publishes the draft as the latest release. It sends about 1.2 GB, so it runs in the background with no time limit; cut off, it is run again and goes on with the same draft. The release is not done until this prints "published with notarized Mac images": a release published with ad-hoc images is one the app updates itself from and macOS then refuses.

### 8. Install the release build here

```
scripts/release-install.sh X.Y.Z
```

It puts the new bundle beside the old and in its place by a rename, never copied over it, since the installed app may be running and a copy over a running app's executable can end it. While the old one runs its files are kept, in `~/Library/Caches/Emaki-replaced.noindex`, until the next install: with them deleted the system refuses every question about its windows, and nothing can move or read them (Mado, December 30, 2026).

The installed Emaki may be the one the agent runs in (`ps -o ppid= -p $PPID` names it), and it goes on as it is until the person quits it.

Keep no other `Emaki.app` on the disk (`dist/`, a scratch folder, `scripts/make-app.sh`'s output): Launchpad and Spotlight list each one. Step 9 removes the ones a release leaves.

### 9. Delete the compiled files

Every release has this step, and is not finished until it has run. Nothing compiled is kept between releases: disk space is worth more here than the minutes the next build takes, and all of it is rebuilt from the source. Do it without being asked, once step 7 printed "published with notarized Mac images" and the installed copy opens:

```
scripts/release-clean.sh
```

- It runs `cargo clean`, which deletes `target/`: every build made while developing and for the release, and with it the dev build's bundle. Months of incremental builds grow it past 80 GB.
- It deletes `dist/`, the two disk images, which are on the release by now.
- It empties the virtual machines (`scripts/vm-clean.R`).
- It asks Spotlight for every `Emaki.app` and fails if there is one other than `/Applications/Emaki.app`.
- It prints `du -sh .` on the repository, which should be well under a gigabyte.

It refuses in two cases: the installed copy is not a notarized release, or `dist/` holds images of a version that is not published (a redo of the release wants them).

`vm-clean.R` empties VMPal's `Windows 11` and `Ubuntu 26`, whichever product left things there: the installers tried, the builds, the trash, the system's old updates and restore points, the machines' snapshots. The freed room goes back to the Mac. The system, the installed app and the build tools stay. A machine that has not run since it was last emptied is passed over, and one with another release's build in it is left to that release. Each is started, emptied and shut down in under a minute, or some minutes after Windows has updated itself, so `release-clean.sh` runs in the background.

The agent cutting the release is often a child of the dev build (`scripts/dev-app.sh`), whose bundle is in `target/`. The script cleans under it all the same: a running program keeps the files it has open, so the app and the session go on. The app has no bundle on disk from then on, so the script ends by handing over: `scripts/relaunch.sh --installed` quits the dev build once the turn is over and opens `/Applications/Emaki.app`. Make it the last command of the release, and tell the person the window they are looking at will close and the installed one will open, with the session there to be continued.

`scripts/relaunch.sh --installed` quits every Emaki, the installed one too, if it is open beside the dev build. When the person is working in the installed one and has said to leave it, neither it nor step 8 is run: delete `target/` and `dist/` with `cargo clean` and `rm -r dist`, empty the virtual machines with `Rscript scripts/vm-clean.R`, and the person quits the dev build and updates the installed one when they are ready.

When the agent is a child of the installed Emaki instead, `ps -o ppid= -p $PPID` names it. Step 8 then put the new bundle in place under a running copy of the last version, which goes on running it: the person quits the installed Emaki and opens it again to run the new one, and the session is there to be continued.

Then what waited for the release is marked as out, in `standards`: `Rscript scripts/records.R todo --shipped emaki`.

### 10. Go back to main

What was written after the tag (a lesson of this release, a document) is committed first, so `git status --short` prints nothing. Then:

```
branch=$(git branch --show-current)
git push origin HEAD
git switch main
git pull --ff-only
git merge "$branch"
git push origin main
```

`git status -sb` says `## main...origin/main` and nothing else. The next piece of work begins from there (`AGENTS.md`, Beginning and ending a piece of work).

## The machines a release is built in

### Windows on this Mac

The Windows installers of both chips are built in VMPal's `Windows 11` machine, which is ARM, and the core's tests run there on ARM and, emulated, on x64. The command:

```
scripts/release-vm.sh "Windows 11" 48 Rscript scripts/release-windows.R vX.Y.Z
```

The script packs the tag's source, sends it with `scripts/release-windows-vm.ps1` to `C:\build\emaki`, runs the tests, builds and packages there with the same `vpk` line as `release.yml`, brings the six files into `dist/` under the release's names, checks each feed against its package (name, size, SHA-256), and deletes the build in the machine. `--chips=arm64` builds one chip, `--no-tests` leaves the tests out, `--keep` leaves the build there. When a step fails, what was compiled stays, and the same command goes on from it. Leave the script's files as they are while it runs: R reads its script as it goes.

With the machine at its usual 16 GB (`Rscript scripts/release-windows.R vX.Y.Z` alone, with the machine running) Emaki 0.9.0 took about an hour and three quarters from nothing: 12 minutes for the ARM tests, 37 for the ARM build, 8 for the x64 tests, 44 for the x64 build, seconds for the packages. Most of a build is its last step, which optimizes the whole program as one on a single core. At its height Windows had given out 40 GB for ARM, more than half of it in its page file, and 17 GB for x64. One chip is built at a time for that reason.

What the machine has for it, once: rustup, Visual Studio 2022 Build Tools with the C++ tools for ARM64 and x64 and the Windows 11 SDK, LLVM (`C:\Program Files\LLVM`, whose clang compiles ring's C on ARM), and the .NET 9 SDK in `~\.dotnet`. The script brings the rest: the toolchain `rust-toolchain.toml` names with both targets, `vpk` at the version of the `velopack` crate in `Cargo.lock`, and git and CMake as folders of their own in `C:\build\tools`, which nothing else on the machine sees. `C:\build\cargo` keeps the downloaded crates for the next release.

The installers are unsigned, as `release.yml`'s are without Azure's secrets. The Store's `.msix` is not made here.

### The Linux packages

All four are built on this Mac, in VMPal's `Ubuntu 26` machine, from the tag:

```
scripts/release-linux.sh X.Y.Z --clean
```

It sends the tag's source into `~/build` there, runs the core's tests, builds and packages arm64 and then x64, copies `Emaki-linux-arm64.AppImage`, `Emaki-linux-arm64.deb`, `Emaki-linux-x64.AppImage` and `Emaki-linux-x64.deb` into `dist/`, and deletes what was compiled. The machine must be running, with agent control on. `scripts/release-linux-vm.sh`, which does the work inside the machine, also takes each step alone (`source`, `roots`, `test`, `build arm64`, `package arm64`, and the same for x64), so a step that failed is run again by itself.

Everything happens in two roots of Ubuntu 22.04 under `~/build/roots`, made by the first run in about ten minutes and kept. A package runs on systems with the C library it was linked to or a newer one, and 22.04's is 2.35. The machine's own is 2.43. The `arm64` root compiles for both chips, x64 with Ubuntu's cross compiler. The `amd64` root runs through qemu and only puts the x64 packages together. Nothing is installed on the machine itself. A new Rust or cargo-packager version is written at the top of `release-linux-vm.sh`, and `~/build/roots` is deleted there (as root) so the next run makes both again.

The last step holds the whole program in memory: up to 37 GB for arm64 and 22 GB for x64 (0.9.0). The machine has 16 GB, so the script turns on a swap file while it builds and removes it after. On 16 GB a release takes about an hour and a quarter. With 48 GB given to the machine in VMPal's settings while it is shut down, no swap is needed. The build runs in a memory group of its own, so a build that wants too much ends alone and leaves the machine up.

The x64 packages have no x64 machine here to be tried on. Their contents are compared with the last release's: the same files in the `.deb` and the AppImage, the same `Depends`, and `objdump -T` naming no GLIBC newer than 2.35.

## From a remote computer

A release can be cut from a session on a remote (`docs/remote.md`), the person at their own computer. Every step above runs on the remote but these:

- **The images are built and signed on GitHub**: `gh workflow run release --ref vX.Y.Z` builds every installer into a draft, which takes hours for the Mac's (Signing in CI, below). The remote's login keychain is locked to anything started over ssh, so neither the Developer ID signature nor the notary credential can be reached there (a test signature fails with `errSecInternalComponent`, `notarytool` with `keychainLocked`). With the five secrets set, `release-check.sh` says CI signs and asks the notary service nothing, step 5 is not done, and `release-publish.sh` finds `dist/` empty and checks CI's images from the outside before it publishes them.
- **Step 6** runs in the VMs of whichever computer has VMPal, through its tools. They are emptied there at the end, with `Rscript scripts/vm-clean.R` in its checkout.
- **Steps 8 and 9 on the person's computer**: `Rscript scripts/remote-build.R --release` installs the published image there by the same rename, deletes the dev build's compiled files there, and opens the installed app once the turn is over. `scripts/release-clean.sh` on the remote deletes its own; it starts nothing there, since no dev build runs on the remote.

## Redoing a release under the same tag

Delete the release and the tag on both sides, cancel a run still going (`gh run cancel <run-id>`), then repeat from step 3 with the new commit:

```
gh release delete vX.Y.Z --yes --repo alkaline-software/emaki
git tag -d vX.Y.Z
git push origin :refs/tags/vX.Y.Z
git tag -a vX.Y.Z -m "Emaki vX.Y.Z"
git push origin vX.Y.Z
```

The Mac images must be rebuilt from the new commit (step 5), the other systems tried again (step 6), and published again (step 7).

Claude Code's auto mode refuses an agent the first three commands, as a destructive git action, unless the person has allowed `gh release delete` and `git push origin :refs/tags/*` in `.claude/settings.local.json`. Without that rule the agent asks the person to run them in a terminal, and goes on from the tag once they are done. A command typed with `!` runs only in the session's own window, the Emaki whose child the session is, not in another Emaki showing the same session.

## Signing in CI

For a release with no signer's Mac at hand. `release.yml`, run by hand on the tag, signs and notarizes on the runner when five repository secrets exist, and step 7's `release-publish.sh`, with nothing in `dist/`, checks its images and publishes them. Write access is enough to set them. Export the Developer ID identity alone (Keychain Access, My Certificates, "Developer ID Application", Export, a `.p12` with a passphrase), or all of the keychain's with:

```
security export -k login.keychain-db -t identities -f pkcs12 -P "<passphrase>" -o /tmp/cert.p12
gh secret set MACOS_CERTIFICATE_P12 --repo alkaline-software/emaki < <(base64 -i /tmp/cert.p12)
gh secret set MACOS_CERTIFICATE_PASSWORD --repo alkaline-software/emaki --body "<passphrase>"
gh secret set APPLE_ID --repo alkaline-software/emaki --body "<Apple ID email>"
gh secret set APPLE_APP_PASSWORD --repo alkaline-software/emaki --body "<app-specific password>"
gh secret set APPLE_TEAM_ID --repo alkaline-software/emaki --body "XC2WL5WN7J"
rm /tmp/cert.p12
```

## Signing on Windows

SmartScreen stops an unsigned installer ("Windows protected your PC"). `release.yml` has `vpk` sign Emaki.exe, Velopack's programs and Setup.exe with Azure Artifact Signing (formerly Trusted Signing) when these exist in the repository, and leaves them unsigned otherwise. Once, in the Azure portal, with an Azure subscription:

1. Create an Artifact Signing account (Basic, about $9.99 a month) in a region; its endpoint is the region's, `https://<region>.codesigning.azure.net/`.
2. Identity validation, Individual (the United States or Canada), with a government ID. It takes from hours to a few business days.
3. A certificate profile of type Public Trust on the validated identity.
4. An app registration (Microsoft Entra ID): its client ID, tenant ID and a client secret. On the signing account, Access control, give it the role Artifact Signing Certificate Profile Signer.
5. Then:

```
gh secret set AZURE_TENANT_ID --repo alkaline-software/emaki --body "<tenant id>"
gh secret set AZURE_CLIENT_ID --repo alkaline-software/emaki --body "<client id>"
gh secret set AZURE_CLIENT_SECRET --repo alkaline-software/emaki --body "<client secret>"
gh variable set ARTIFACT_SIGNING_ENDPOINT --repo alkaline-software/emaki --body "https://<region>.codesigning.azure.net/"
gh variable set ARTIFACT_SIGNING_ACCOUNT --repo alkaline-software/emaki --body "<account name>"
gh variable set ARTIFACT_SIGNING_PROFILE --repo alkaline-software/emaki --body "<certificate profile name>"
```

The client secret expires (two years at most): set a new one before it does. A new certificate still gets SmartScreen's warning for the first releases, until downloads build its reputation; the same identity across releases keeps what was built. `Get-AuthenticodeSignature .\Emaki-windows-x64-setup.exe` on Windows says whether a release's installer is signed.

## The Microsoft Store

The Store signs what it sells, so its copy never meets SmartScreen. Once:

1. Register as an individual developer at storedeveloper.microsoft.com (free) with a Microsoft account.
2. In Partner Center, create a new app and reserve the name Emaki.
3. Product management, Product identity gives three values. Then:

```
gh variable set STORE_IDENTITY_NAME --repo alkaline-software/emaki --body "<Package/Identity/Name>"
gh variable set STORE_PUBLISHER --repo alkaline-software/emaki --body "<Package/Identity/Publisher>"
gh variable set STORE_PUBLISHER_NAME --repo alkaline-software/emaki --body "<Package/Properties/PublisherDisplayName>"
```

Each release then leaves `Emaki-windows-x64.msix` and `Emaki-windows-arm64.msix` with the release run. After step 7:

```
gh run download <run-id> --repo alkaline-software/emaki --pattern 'store-*' --dir dist/store
```

In Partner Center, start a submission, upload both packages under Packages, fill the listing the first time (the description and screenshots), and submit. The package asks for two restricted capabilities, `runFullTrust` and `unvirtualizedResources`; for the second the submission asks why: a terminal app whose shells and agents must install into the real AppData, where the rest of the system sees what they install. Certification takes from hours to a few days. The Store updates its copies itself; the app shows no Updates in Settings there.

## The Snap Store

App Center warns "Potentially unsafe" about every `.deb` opened from a file, whoever made it; a snap from the Snap Store installs with no warning, and snapd keeps it current. Once:

1. Sign in at snapcraft.io with an Ubuntu One account and register the name `emaki` (snapcraft.io/register-snap).
2. Ask for classic confinement: a post in the "store-requests" category of forum.snapcraft.io, naming the snap and why. Emaki is a terminal app for coding agents: it runs the person's shell and agents, which must install and run as they do outside it, and it reads their sessions in `~/.claude` and `~/.codex`, which a strict snap cannot see. The reviewers answer on the forum, in days to a couple of weeks.
3. The upload credentials, from any machine with snapcraft (`sudo snap install snapcraft --classic` on Ubuntu, `brew install snapcraft` on a Mac):

```
snapcraft export-login --snaps=emaki --acls package_access,package_push,package_update,package_release - | gh secret set SNAPCRAFT_STORE_CREDENTIALS --repo alkaline-software/emaki
```

4. Once classic is granted:

```
gh variable set SNAP_CHANNEL --repo alkaline-software/emaki --body stable
```

Each release run makes `emaki_amd64.snap` and `emaki_arm64.snap` and keeps them with the run (`snap-amd64`, `snap-arm64`); with the secret and the variable set it uploads both and releases them to that channel. Before then, the first upload is by hand, and waits for the classic review:

```
gh run download <run-id> --repo alkaline-software/emaki --pattern 'snap-*' --dir dist/snap
snapcraft upload --release=stable dist/snap/snap-arm64/emaki_arm64.snap
snapcraft upload --release=stable dist/snap/snap-amd64/emaki_amd64.snap
```

The store page (snapcraft.io/emaki) takes its icon, screenshots and links from the listing in the snap's dashboard, filled once.

## The pieces a release depends on

**The icon.** Change the drawing in `scripts/icon/icon.html`, run `scripts/make-icon.sh` (WebKit, so on a Mac) to remake `crates/emaki-app/assets/icon`, rebuild, and commit the assets. Open the page in a browser to see every size on one sheet. How it is drawn is in `docs/platform.md`, The app icon.

**The disk-image background.** `scripts/dmg/background.png`, drawn by `scripts/dmg/background.py` (Pillow, LXGW WenKai Medium) in the app's cream and its periwinkle accent: "Drag Emaki to Applications" and an arrow, 1320x840 at 2x for the 660x420 Finder window. Run the script only when the picture changes; the PNG is committed.

**The layout.** `release-mac.sh` mounts a read-write image and has Finder set the window, the icons and the background, then converts to a compressed read-only image. Only Finder writes a `.DS_Store` Finder honors, so the layout is not generated offline. This works on the GitHub macOS runners too.

## When something fails

Every failure met while cutting a release gets a line here once it is solved, with what would have caught it, and the steps above are changed so it is caught before the tag next time.

- **A feature that runs a command of its own does nothing on Windows** (v0.8.0, found in step 6: Codex's update, `docs/agents.md`, By itself): the tests run no such command there and the Windows check is of types. What a release adds that starts a program is tried in the Windows VM before step 4, and one that cannot be fixed in time is left out of that system's notes.
- **A test passes here and fails on Windows or Linux**: the tests run there in step 5, in the machines, so the tag is redone for it. Windows has failed on its own rules: a file name's trailing dot is ignored, so `main.rs.` answered as `main.rs` (v0.1.6, after the tag).
- **"API rate limit exceeded" from `gh`** (v0.7.0, with Kotoba's release beside it): GitHub allows an account 5,000 requests an hour, shared by every tool signed in to it (`gh`, each agent's session, GitHub Desktop), and `gh run watch` asks every 3 seconds unless told otherwise, several requests each time, so two releases watched at once spent the hour and publishing was refused until it reset. Step 4 watches once a minute (`--interval 60`); keep to one watcher a run, and a loop of your own that asks GitHub waits a minute between asks too. `gh api rate_limit` says what is left and does not count against it.
- **A test that makes a git repository fails on Windows only, on a line end**: Git for Windows has `core.autocrlf` on, so a file it checks out or restores comes back with `\r\n`. A test's own repository sets `core.autocrlf false` with `git config`, not `-c` on the test's own commands: the code under test runs git itself and reads the repository's settings.
- **A git test fails on Windows only, on a remote that is a folder**: a test's remote is a temp folder, `C:/Users/...` there, and a parser of remotes that takes `x:y` for `host:path` reads it as a host "C". One letter before the colon is a drive (`git::host_of`), as git has it.
- **A path test fails on Windows only, `…\alkaline\kotoba` against `…\alkaline/kotoba`**: the test joined `"alkaline/kotoba"` to a folder as one string, which keeps its `/` on Windows, while the code joins a part at a time, as every folder a session names is written there (v0.5.0, before the tag). A test's paths are joined a part at a time too.
- **A git test fails on Windows only, on an object that is not there**: `canonicalize` gives Windows' long form of a path (`\\?\C:\…`), which most of git takes and `hash-object` cannot open (v0.8.3, before the tag). A whole path is given to git by `git::said`, which takes the long form's mark off.
- **To try a Windows failure without a whole build**: `CARGO_TARGET_DIR=target/xwingnu CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc cargo test --locked -p emaki-core --tests --target x86_64-pc-windows-gnu --no-run` makes the tests' programs, which run in the Windows VM once stripped, with a MinGit unzipped beside them on the PATH: two minutes, where CI takes the better part of an hour.
- **A test that renames a folder fails on Windows only, at the rename**: Windows refuses to rename a folder while a file in it is open, which a Mac and Linux allow (v0.5.1, before the tag). Code that holds a file open must not hold it there, or the person cannot rename the folder; the test runs where the code does.
- **A test that runs a Unix shell fails on Windows only**, with nothing on its error output: the `bash` a Windows machine finds does not read a file a Mac's or Linux's does (v0.4.1, before the tag). A test of something only Unix uses is `#[cfg(unix)]`, as the code it tests is.
- **A test overflows its stack on Windows only** ("has overflowed its stack"): Windows gives a thread a megabyte, a Mac and Linux eight, and a reader that recurses as deep as a document is nested (Typst's parser and layout under a Typst or LaTeX file, or a formula) passed here. Such reading runs on a thread of its own with a deep stack (`on_deep_stack`), and `release-check.sh` runs the core tests again with a megabyte (`RUST_MIN_STACK`).
- **On Windows the window opens a little lower at each launch**: its place was saved from the wrong bounds (`docs/window.md`, What the window remembers). Step 6 closes and opens the window twice to catch it.
- **A Linux package job fails with appimagetool's "this program/script has mode 0744"** for `AppRun` (v0.6.0, x64): appimagetool refuses an AppImage file other users cannot execute, and cargo-packager writes the tools it downloads with mode 764. The step before Package puts `AppRun` in cargo-packager's tools folder with mode 755 first, which cargo-packager then leaves as it is; if a new cargo-packager takes it from another address or name, change that step to match.
- **`release-mac.sh` stops with "Finder ... AppleEvent timed out (-1712)"**: macOS asked whether the terminal may control Finder and nobody answered. Allow it (System Settings, Privacy & Security, Automation) and run the script again.
- **`release-mac.sh --notarize` or `release-check.sh` stops with "No Keychain password item found for profile: notarytool-profile"** while the profile is in place: the Mac's screen is locked. `store-credentials` keeps the profile in the keychain that opens only while the screen is unlocked, and this Mac locks it the moment the display sleeps, so a release run overnight finds no profile from then on, in an agent's session or anyone's, while builds and CI go on. It is not the sandbox or which Emaki the session runs in. Notarize while the person is at the Mac; a run that reaches step 5 with the screen locked waits for it.
- **`release-check.sh` stops with "HTTP status code: 403. A required agreement is missing or has expired"**: Apple issued a new Apple Developer Program License Agreement and it has not been accepted (v0.5.4, before the tag). The person accepts it at developer.apple.com/account, as the team's Account Holder; the account page's Agreements section lists each with the date it was accepted. The notary service takes a few minutes to see it: run `xcrun notarytool history --keychain-profile notarytool-profile` once a minute until it answers, then the check again.
- **The bump rewrites hundreds of lines of `Cargo.lock`**: `cargo check` without `--locked` after the version changed, or `cargo update --workspace`, resolves the whole lock again, and moved zed's crates and others to new versions (v0.5.1, before the commit). A release ships the dependencies that were tested; step 1 changes the two version lines by hand. Put the lock back with `git checkout Cargo.lock` and do that.
- **`release.yml`, run by hand, refuses the tag with "Cargo.toml says X but the tag is vY", "CHANGELOG.md has no section '## vX.Y.Z'", a `--locked` failure, or a Windows job's "cannot find type" or unresolved import**: `scripts/release-check.sh` was skipped, which catches each of these. Fix it (a line used on every platform that leans on something gated for Unix or macOS, for the last), commit, redo the tag.
- **Notarization rejected**: `xcrun notarytool log <submission-id> --keychain-profile notarytool-profile`. The usual causes are a binary signed without `--options runtime` or an unsigned helper inside the bundle; the script signs with `--deep` and the hardened runtime, so look for a new binary the packager added.
- **The Finder layout step fails**: the volume `Emaki vX.Y.Z` was already mounted, or Finder had no session. The script detaches a stale volume first; `hdiutil info` shows what is mounted.
- **Two Emakis in Launchpad or Spotlight**: a second bundle somewhere on disk. `mdfind "kMDItemFSName == 'Emaki.app'"` lists them; keep only `/Applications/Emaki.app`. The dev build's bundle is made in `target/debug/dev.noindex/`, which Spotlight passes by, and step 9 removes it with the rest of `target/`.
- **The Mac images on the release are ad-hoc signed**, or macOS says the app "cannot be opened" after an update: step 7 was skipped. Run `scripts/release-publish.sh X.Y.Z`. To check an installed copy: `spctl -a -vv /Applications/Emaki.app` must say "Notarized Developer ID"; "rejected" with `Signature=adhoc` from `codesign -dv` is CI's image. Reinstall from `dist/` (step 8).
- **"Node.js NN is deprecated" on a run**: an action is a major version behind. `gh api repos/<owner>/<action>/releases/latest -q .tag_name` gives the current one; move `rust.yml` and `release.yml` together.
