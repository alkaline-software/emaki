#!/usr/bin/env bash
# Emaki's Linux packages and the core's tests, on an ARM Ubuntu machine
# (docs/release.md). It runs in the machine, as root, from the folder it
# may write in (~/build there), and writes nowhere else.
# scripts/release-linux.sh, on the Mac, sends it there and runs it.
#
#   release-linux-vm.sh source <emaki.tar.gz>   the source to build, in place of the last
#   release-linux-vm.sh roots                   the two Ubuntu 22.04 roots, made once
#   release-linux-vm.sh test                    cargo test -p emaki-core
#   release-linux-vm.sh build arm64|x64         target/<triple>/release/Emaki
#   release-linux-vm.sh package arm64|x64       work/out/Emaki-linux-<arch>.AppImage and .deb
#   release-linux-vm.sh clean                   what was compiled, deleted; the roots stay
#
# A package runs on systems no older than the C library it is linked to,
# so all of it is done in a root of Ubuntu 22.04, as release.yml's runners
# are. Two roots: `arm64` compiles for both chips, x64 with Ubuntu's cross
# compiler and its x64 libraries, at the processor's own speed; `amd64`,
# run through qemu, only puts the x64 packages together, since
# linuxdeploy is an x64 program that collects the libraries of the system
# it stands in.
set -euo pipefail

RUST=1.100.0        # the version rust.yml and release.yml name
PACKAGER=0.11.8     # cargo-packager's, the same
BASE=https://cdimage.ubuntu.com/ubuntu-base/releases/22.04/release
B=$(cd "$(dirname "$0")" && pwd)
W=$B/work
[ "$(id -u)" = 0 ] || { echo "run as root"; exit 1; }
mkdir -p "$W/out" "$B/roots" "$B/get"
chown 1000:1000 "$W" "$W/out"

# In a memory group of its own, two GB short of the machine's: links that
# want more than there is end this script alone. Without it the kernel
# ends whatever it likes, VMPal Tools and the desktop among them.
if [ -z "${EMAKI_SCOPED:-}" ]; then
  most=$(($(awk '/^MemTotal/ {print $2}' /proc/meminfo) / 1024 - 2048))
  exec systemd-run --quiet --scope --collect -p MemoryMax=${most}M --setenv=EMAKI_SCOPED=1 /bin/bash "$B/$(basename "$0")" "$@"
fi

# The same list as release.yml, less what is the runner's own.
LIBS="libssl-dev libzstd-dev libfontconfig-dev libfreetype-dev libwayland-dev libx11-xcb-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libvulkan-dev libvulkan1 mesa-vulkan-drivers libasound2-dev"

step() {
  local name=$1 t=$SECONDS; shift
  echo "== $name"
  "$@"
  echo "== $name: $((SECONDS - t)) s, at most $(($(cat "/sys/fs/cgroup$(cut -d: -f3 /proc/self/cgroup)/memory.peak") / 1048576)) MB of memory and $(($(cat "/sys/fs/cgroup$(cut -d: -f3 /proc/self/cgroup)/memory.swap.peak") / 1048576)) MB of swap"
}

# The last step holds the whole program at once: up to 37 GB for arm64, 22 for x64
# (Emaki 0.9.0). Where the machine has less than 44, a swap file stands in
# for the rest while it runs, and is gone after.
with_room() {
  local has=$(($(awk '/^MemTotal/ {print $2}' /proc/meminfo) / 1000000))
  if [ "$has" -lt 44 ]; then
    trap 'swapoff "$B/swap" 2>/dev/null || true; rm -f "$B/swap"' EXIT
    swapoff "$B/swap" 2>/dev/null || true
    rm -f "$B/swap"; (umask 077; fallocate -l $((48 - has))G "$B/swap"); mkswap -q "$B/swap"; swapon -p 10 "$B/swap"
  fi
  "$@"
}

# in_root <arm64|amd64> <user> <script>: a shell in the root, in mount,
# process and user namespaces of its own. When it ends, its mounts, its
# processes and the x64 emulation's registration are gone with it: the
# machine itself never learns to run x64.
in_root() {
  local arch=$1 user=$2 script=$3 root=$B/roots/$1
  R=$root W=$W Q=$B/qemu/usr/bin/qemu-x86_64 ARCH=$arch U=$user S=$script \
  unshare --user --map-users=all --map-groups=all --mount --pid --fork --kill-child --propagation private \
    /bin/bash -euo pipefail -c '
      mount --bind "$R" "$R"
      mount --rbind /dev "$R/dev"
      mount -t proc proc "$R/proc"
      mount -t tmpfs -o mode=1777 tmpfs "$R/tmp"
      mkdir -p "$R/work"; mount --bind "$W" "$R/work"
      cp -L /etc/resolv.conf "$R/etc/resolv.conf"
      if [ "$ARCH" = amd64 ]; then
        m=$R/proc/sys/fs/binfmt_misc; mount -t binfmt_misc binfmt_misc "$m"
        # The eight bytes an AppImage writes its own mark in are not asked about.
        printf "%s" ":emaki-x64:M::\x7fELF\x02\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x02\x00\x3e\x00:\xff\xff\xff\xff\xff\xfe\xfe\x00\x00\x00\x00\x00\x00\x00\x00\x00\xfe\xff\xff\xff:$Q:F" > "$m/register"
      fi
      h=/root; [ "$U" = root ] || h=/home/$U
      # This shell stays, as the first process in there: it is the one that takes in what a parent left behind.
      chroot "$R" /usr/bin/env -i HOME="$h" USER="$U" LANG=C.UTF-8 TERM=dumb DEBIAN_FRONTEND=noninteractive \
        PATH=/opt/rust/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
        RUSTUP_HOME=/opt/rustup CARGO_HOME=/work/cargo CARGO_TERM_COLOR=never \
        setpriv --reuid "$U" --regid "$U" --init-groups /bin/bash -euo pipefail -c "$S" || exit $?
    '
}

make_root() {
  local arch=$1 root=$B/roots/$1 tar=ubuntu-base-22.04.5-base-$1.tar.gz extra=""
  [ -e "$root/.ready" ] && return
  rm -rf "$root"; mkdir -p "$root"
  (cd "$B/get"
   curl -fsSLO "$BASE/$tar"; curl -fsSLO "$BASE/SHA256SUMS"; curl -fsSLO "$BASE/SHA256SUMS.gpg"
   gpgv --keyring /usr/share/keyrings/ubuntu-archive-keyring.gpg SHA256SUMS.gpg SHA256SUMS
   grep " \*$tar\$" SHA256SUMS | sha256sum -c -)
  tar xpf "$B/get/$tar" -C "$root" --numeric-owner
  # No service is to be started by a package installed in here.
  printf '#!/bin/sh\nexit 101\n' > "$root/usr/sbin/policy-rc.d"; chmod 755 "$root/usr/sbin/policy-rc.d"
  if [ "$arch" = arm64 ]; then
    {
      for s in jammy jammy-updates jammy-security; do
        echo "deb [arch=arm64] http://ports.ubuntu.com/ubuntu-ports $s main universe"
        echo "deb [arch=amd64] http://archive.ubuntu.com/ubuntu $s main universe"
      done
    } > "$root/etc/apt/sources.list"
    extra="g++-x86-64-linux-gnu $(printf '%s:amd64 ' $LIBS)"
    in_root arm64 root "dpkg --add-architecture amd64"
  fi
  in_root "$arch" root "
    apt-get update -q
    apt-get install -y -q --no-install-recommends ca-certificates curl git time python3 \
      build-essential clang cmake pkg-config libfuse2 file squashfs-tools $LIBS $extra
    apt-get clean
    useradd -m -u 1000 -s /bin/bash builder
    mkdir -p /opt/rust /opt/rustup; chown builder:builder /opt/rust /opt/rustup /work /work/out"
  if [ "$arch" = arm64 ]; then
    in_root arm64 builder "
      $CROSS
      cd /tmp
      at=https://static.rust-lang.org/rustup/dist/aarch64-unknown-linux-gnu/rustup-init
      curl -fsSLO \$at; curl -fsSLO \$at.sha256
      [ \"\$(cut -d' ' -f1 rustup-init.sha256)\" = \"\$(sha256sum rustup-init | cut -d' ' -f1)\" ]
      chmod +x rustup-init
      CARGO_HOME=/opt/rust ./rustup-init -y -q --no-modify-path --profile minimal --default-toolchain $RUST --target x86_64-unknown-linux-gnu
      cargo install cargo-packager --version $PACKAGER --locked --root /opt/rust --target-dir /tmp/a
      cargo install cargo-packager --version $PACKAGER --locked --root /work/packager-x64 --target-dir /tmp/b --target x86_64-unknown-linux-gnu"
  else
    # No Rust in here: rustc does not run through qemu, and all that is
    # asked of cargo is the workspace's metadata, which the ARM root writes.
    printf '#!/bin/sh\nexec cat /work/metadata.json\n' > "$root/opt/rust/cargo-metadata"
    chmod 755 "$root/opt/rust/cargo-metadata"
    install -D -m 755 "$W/packager-x64/bin/cargo-packager" "$root/opt/rust/bin/cargo-packager"
  fi
  touch "$root/.ready"
}

# What cargo and the C compiler's callers are told to build for x64 in the ARM root.
CROSS='
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=x86_64-linux-gnu-gcc
export CC_x86_64_unknown_linux_gnu=x86_64-linux-gnu-gcc CXX_x86_64_unknown_linux_gnu=x86_64-linux-gnu-g++ AR_x86_64_unknown_linux_gnu=x86_64-linux-gnu-ar
export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_x86_64_unknown_linux_gnu=x86_64-linux-gnu-pkg-config
'

roots() {
  # The emulator, taken out of its package and installed nowhere.
  if [ ! -x "$B/qemu/usr/bin/qemu-x86_64" ]; then
    (cd "$B/get" && rm -f qemu-user_*.deb && apt-get download -q qemu-user && dpkg-deb -x qemu-user_*.deb "$B/qemu")
  fi
  step "the arm64 root" make_root arm64
  step "the amd64 root" make_root amd64
}

triple() { case $1 in arm64) echo aarch64-unknown-linux-gnu ;; x64) echo x86_64-unknown-linux-gnu ;; *) echo "arm64 or x64, not $1" >&2; exit 1 ;; esac; }

case ${1:-} in
  source)
    rm -rf "$W/emaki"; mkdir -p "$W/emaki"
    # The files take the time they are unpacked at: cargo builds again what is newer than its last build.
    tar xzmf "$2" -C "$W/emaki" --no-same-owner
    chown -R 1000:1000 "$W/emaki" ;;
  roots) roots ;;
  test)
    # Without debug information: seven test programs are linked at once, and
    # with it each link takes 3 GB and more. The tests are the same.
    step "tests" in_root arm64 builder '
      cd /work/emaki
      export EMAKI_HOME=/tmp/emaki-home CLAUDE_CONFIG_DIR=/tmp/claude CODEX_HOME=/tmp/codex
      export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
      cargo test -p emaki-core --locked --target-dir /work/target-test' ;;
  build)
    t=$(triple "$2")
    step "build $2" with_room in_root arm64 builder "
      $CROSS
      cd /work/emaki
      /usr/bin/time -f 'largest process: %M KB; %e s' cargo build --release --locked -p emaki-app --target $t --target-dir /work/target" ;;
  package)
    t=$(triple "$2"); arch=${t%%-*}; root=arm64; [ "$2" = arm64 ] || root=amd64
    export_metadata='cd /work/emaki; CARGO_TARGET_DIR=/work/target cargo metadata --format-version 1 --locked > /work/metadata.json'
    [ "$root" = arm64 ] || in_root arm64 builder "$export_metadata"
    # AppRun is put there first so that all may execute it (release.yml says why).
    step "package $2" in_root $root builder "
      tools=\$HOME/.cache/.cargo-packager/AppImage; mkdir -p \"\$tools\"
      curl --proto '=https' --tlsv1.2 --retry 5 -fsSL https://github.com/tauri-apps/binary-releases/releases/download/apprun-old/AppRun-$arch -o \"\$tools/AppRun-$arch\"
      chmod 755 \"\$tools/AppRun-$arch\"
      cd /work/emaki; rm -rf dist
      export APPIMAGE_EXTRACT_AND_RUN=1 CARGO_TARGET_DIR=/work/target
      [ $root = arm64 ] || export CARGO=/opt/rust/cargo-metadata
      cargo-packager --release -p emaki-app --target $t --formats appimage,deb
      mv dist/*.AppImage /work/out/Emaki-linux-$2.AppImage
      mv dist/*.deb /work/out/Emaki-linux-$2.deb
      ls -l /work/out" ;;
  clean) rm -rf "$W/emaki" "$W/target" "$W/target-test" "$W/out"; du -sh "$B" ;;
  *) sed -n '2,13p' "$0"; exit 1 ;;
esac
