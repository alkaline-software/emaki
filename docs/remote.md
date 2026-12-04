# Working remotely

About developing Emaki from a session on another computer, for any two computers: the person sits at one, **the person's computer**, while Claude Code runs on the other, **the remote**, reached through Emaki's Connected Devices. Either may be changed for another at any time, and nothing here belongs to one pair. What Connected Devices does for everyone is in `docs/core.md` (other computers) and `docs/window.md` (its settings page); this is how this repository is worked on that way.

## Rules

- **Nothing is compiled on the person's computer.** It may be a laptop, whose battery a compile drains; the remote is the one with the computing power. The build is made on the remote and sent there (`scripts/remote-build.R`).
- **Never copy files there by hand.** A copy by hand wrote over whatever was there. The script sends the changes, checks what is there first, and names any file it will not write over.
- **The person's own processes there are theirs.** Nothing there is killed by hand, and no program there is run to read its version. Their dev build is relaunched only by the script, after the turn; a look at a change before that is a probe copy beside it, with its own `EMAKI_HOME` (`docs/probing.md`).
- **A host key is trusted only once it is checked.** A new way to a computer is trusted by comparing the key it offers with the computer's own, read over a way already trusted (Trust, below). Never `StrictHostKeyChecking=no`, and never a key taken on its word.
- **Addresses and names of the person's computers are not written in this repository.** It is public.

## What a pair needs

ssh goes both ways, and each way is set up on its own:

| Way | What it is for | Set up by | Kept in |
|---|---|---|---|
| The person's computer → the remote | Connected Devices: the remote's sessions, an agent started there, its files | Emaki, when the remote is added in Connected Devices | the remote's `~/.ssh/authorized_keys` (the person's computer's key); the person's computer's `~/.ssh/known_hosts` (the remote's host key) |
| The remote → the person's computer | `scripts/remote-build.R`: the changes, the build and the relaunch sent there; probe copies run there | hand, once a pair (below) | the person's computer's `~/.ssh/authorized_keys` (the remote's key); the remote's `~/.ssh/known_hosts` (the person's computer's host key, under each way to it) |

Emaki writes the first way's two entries itself (`docs/core.md`: `install_key`, `StrictHostKeyChecking=accept-new`), and nothing in the app needs the second. The second is for developing Emaki alone, and a new pair, or a pair with either computer changed, has none of it.

### Setting up the way back

On a new pair, or when either computer has been changed for another:

1. **Remote Login on the person's computer.** Connected Devices shows it, under Other computer → This computer, with its address; on a Mac it is System Settings › General › Sharing › Remote Login.
2. **A key on the remote.** `ls ~/.ssh/id_ed25519.pub` there; with none, `ssh-keygen -t ed25519` (a remote added in Connected Devices from another computer may have none of its own).
3. **The remote's key in the person's computer's `authorized_keys`.** From the remote, `ssh-copy-id <user>@<the person's computer>`, the person's password typed once; or the line in the remote's `~/.ssh/id_ed25519.pub` added by hand to `~/.ssh/authorized_keys` on the person's computer.
4. **The person's computer's host key on the remote**, under each way the remote may reach it (Trust, below). The first time there is no way already trusted: compare the fingerprint `ssh-keyscan` gets from the remote with the one the person's computer shows at its own screen, `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`.
5. **Check**, from the remote, each way: `ssh -o BatchMode=yes <way> hostname`, then `Rscript scripts/remote-build.R --send`.

What each failure says is missing:

- "Permission denied (publickey…)": step 3, the remote's key is not let in there.
- "Host key verification failed": step 4 for that way.
- "Connection refused" or a time-out: step 1, or the way does not reach the person's computer from where the remote is.

### When a computer is changed

- **A new person's computer:** steps 1 to 5 for it. Its host key is new: on the remote, take the old computer's entries out of `known_hosts` (`ssh-keygen -R <way>` for each way it had) before trusting the new one under them, or ssh refuses the way as a changed key. In Connected Devices on the new computer, add the remote again.
- **A new remote:** add it in Connected Devices on the person's computer, which lets the person's computer in there, then steps 2 to 5 on it. The old remote's key can be taken out of the person's computer's `authorized_keys`.

## Which computer is which

A session on a remote has `SSH_CONNECTION` set, and its first address is the person's computer as the connection reached it: an address on the local network, or a private network's (Tailscale) from anywhere. Without `SSH_CONNECTION` the session is on the person's own computer, and the build and relaunch are the ones in `AGENTS.md`, Running it.

## Building and relaunching

At the end of a task that changed the app, `Rscript scripts/remote-build.R` in place of the build and relaunch; after each commit, `Rscript scripts/remote-build.R --commit`. Its options are in its head (`--send`, `--folder`, `--to=<way>`). It is written for two Macs: a folder of its own there is under `~/Library/Caches`, and the relaunch there is `scripts/relaunch.sh`.

- It sends the changes to the person's checkout of this repository, the one at the same place under the home, writing over no file there that is not as its last commit or the script's last send has it. Anything else there is the person's: the script names the files and sends nothing.
- It compiles on the remote without debugging information, into a target folder of its own (`target/air`, a name and no more), so the remote's own build keeps its cache, then sends the program there and relaunches it.
- After a commit it moves the checkout's branch there onto the same commit, and says when that checkout is clean of what was sent.
- With no checkout there, or one on another branch or commit, it builds in a folder of its own there (`~/Library/Caches/emaki-dev/emaki`).
- Files go by rsync, each written beside itself and moved in, and are checked after by their hashes. A changed file arrives with the time it arrives at, so cargo builds it again.

## The relaunch there

The relaunch waits for the turn to end, as it does on one computer (`AGENTS.md`, Running it), on the copy of this session's registry record that the window there keeps (`scripts/relaunch.sh --record`): the turn is the remote's, and the window there sees it through its copy. Any dev build there is quit, the checkout's or the folder of its own's, since they are the same app twice.

## Signing over ssh

The dev build is signed by its own signer, "Emaki Dev", in a keychain of its own (`docs/platform.md`). The developer's identity is in the login keychain, which the system keeps locked to anything started over ssh, as a build sent from the remote is relaunched there: signed with it, the build fell back to no signer, and the person was asked for the Documents folder and the Desktop again at every build.

## Reaching the person's computer

ssh from the remote runs with `BatchMode` and the host keys in its `~/.ssh/known_hosts`: a key signs in, nothing is typed, and a host whose key is not known is refused. The person's computer may have several ways to it, one host key for all of them:

- On a private network: its Tailscale address or name, which reaches it from anywhere.
- On a local network: its name there (`<name>.local`, `scutil --get LocalHostName` on a Mac), its address on the network, and the link-local address a connection on the network comes from (`fe80::…%<interface>`), which is what `SSH_CONNECTION` names when both are on it.

The script sends to a link-local address as to any other: rsync and git write a path there as `host:path`, which an IPv6 address's own colons break and macOS's rsync takes no brackets for, so they name a stand-in and ssh is given the address (`HostName`, its scope's `%` doubled, since ssh expands `%`). ssh looks the key up by the address all the same.

Each way the script may be given is in the remote's `known_hosts` under its own name. When `SSH_CONNECTION` names one that is not (a new network, an address that changed, a computer changed), the script stops at "Host key verification failed": trust that way as below, or name one that is with `--to=<way>`.

### Trust

To trust a new way to a computer from another, here the person's computer from the remote:

1. Read its public host keys over a way already trusted: `ssh <trusted> 'cat /etc/ssh/ssh_host_ed25519_key.pub /etc/ssh/ssh_host_ecdsa_key.pub /etc/ssh/ssh_host_rsa_key.pub'`. These are public keys, not secrets. With no way trusted yet, read them at that computer's own screen.
2. Ask the new way what it offers, and compare: `ssh-keyscan -t ed25519 <new> | ssh-keygen -lf -` against `ssh-keygen -lf` of the key read in step 1. The fingerprints must be the same; if they are not, stop: the new way is another computer.
3. Add the keys from step 1 under the new way's name, a line a key: `<new> <type> <key>` at the end of `~/.ssh/known_hosts`, several names at once parted by commas.
4. Check: `ssh -o BatchMode=yes <new> hostname`.

The keys added are the ones read over the trusted way, never the ones the new way offered, which are only compared. To take a way back, `ssh-keygen -R <way>`.

## Releasing from the remote

`docs/release.md`, From a remote computer: the Mac images signed in CI, the VMs wherever VMPal is, and the end of the release on the person's computer by `remote-build.R --release`.

## Looking at a change there

A probe copy runs on the person's computer, beside their dev build, from a program built on the remote into its target folder and sent alone: its own `EMAKI_HOME`, Claude's and Codex's homes in a scratch folder, `EMAKI_GO` steps with `winshot:` pictures written there and brought back (`docs/probing.md`). It reads the person's saved devices only as copies with every one switched off, so it never connects to one, and it starts no Claude session. Keep the windows few: a look for a small change is not needed, and each window opens on the person's screen.
