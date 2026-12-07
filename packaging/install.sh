#!/usr/bin/env bash
# Installs Dailies from its GitHub release, on macOS or Linux (#35, ADR-0018):
#
#   curl -fsSL https://github.com/ingoswaldo/dailies/releases/latest/download/install.sh | bash
#
# Every release carries this script as its install.sh, with that release's version filled
# in below by scripts/release, so the URL above installs the latest release. It checks
# each download against the release's SHA256SUMS. It installs for the current user:
#
#   macOS  Dailies.app in /Applications (~/Applications when that isn't writable), and
#          ~/.local/bin/dailies, a link to the CLI inside it
#   Linux  the app (dailies-linux) and the CLI (dailies) in ~/.local/bin, the app's
#          .desktop entry and icon in ~/.local/share; x86_64 only. When GTK 4, libadwaita
#          or VTE is missing, it installs them with `sudo apt-get` where it can.
#
# Running it again upgrades. Dailies installed with Homebrew stays Homebrew's: the script
# says to use brew instead. It never touches ~/.dailies, where your sessions' worktrees,
# databases and settings live.
#
#   install.sh                      install or upgrade to this script's version
#   install.sh --version 0.2.0      install that release instead (or DAILIES_VERSION=0.2.0)
#   install.sh --uninstall          remove what it installed, leaving ~/.dailies
#
# Through a pipe, options go after `bash -s --`:
#
#   curl -fsSL …/install.sh | bash -s -- --uninstall
#
# For testing, DAILIES_RELEASES_URL replaces https://github.com/ingoswaldo/dailies/releases
# (a file:// URL works) and DAILIES_APPLICATIONS_DIR replaces /Applications; with it set,
# --uninstall leaves the system's clean URLs alone.
#
# Written for the bash 3.2 macOS ships, and read whole before it runs anything, so a
# download cut short does nothing.
set -euo pipefail

# The version this script installs; scripts/release fills it in for each release.
default_version=""

main() {
  releases_url=${DAILIES_RELEASES_URL:-https://github.com/ingoswaldo/dailies/releases}
  app_id=dev.dailies.Dailies
  bin_dir="$HOME/.local/bin"

  local version=${DAILIES_VERSION:-} action=install
  while [ "$#" -gt 0 ]; do
    case "$1" in
      --version)
        [ "$#" -ge 2 ] || die "--version needs a version, such as 0.2.0"
        version=${2#v}
        shift 2
        ;;
      --version=*)
        version=${1#--version=}
        version=${version#v}
        shift
        ;;
      --uninstall)
        action=uninstall
        shift
        ;;
      -h | --help)
        usage
        return
        ;;
      *) die "unknown option '$1' (expected --version <version>, --uninstall or --help)" ;;
    esac
  done
  version=${version:-$default_version}

  case "$(uname -s)" in
    Darwin) system=macos ;;
    Linux) system=linux ;;
    *) die "Dailies runs on macOS and Linux, not $(uname -s)" ;;
  esac

  if [ "$action" = uninstall ]; then
    defer_to_homebrew uninstall
    "uninstall_$system"
    return
  fi
  [ -n "$version" ] || die "no version to install: pass --version <version>"
  case "$version" in
    [0-9]*.[0-9]*.[0-9]*) ;;
    *) die "'$version' isn't a version such as 0.2.0" ;;
  esac
  defer_to_homebrew upgrade
  need curl
  work=$(mktemp -d "${TMPDIR:-/tmp}/dailies-install.XXXXXX")
  trap 'rm -rf "$work"' EXIT
  "install_$system"
}

usage() {
  cat <<USAGE
Installs Dailies${default_version:+ $default_version} from its GitHub release, for the current user.

  install.sh                    install, or upgrade to this release
  install.sh --version 0.2.0    install that release instead (or DAILIES_VERSION=0.2.0)
  install.sh --uninstall        remove Dailies, leaving ~/.dailies

Through a pipe: curl -fsSL <url>/install.sh | bash -s -- --uninstall
More: https://github.com/ingoswaldo/dailies#install
USAGE
}

die() {
  echo "dailies install: $*" >&2
  exit 1
}

say() { echo "==> $*" >&2; }

need() { command -v "$1" >/dev/null || die "needs $1, which isn't installed"; }

# `defer_to_homebrew <upgrade|uninstall>`: stops when Homebrew installed Dailies, so the
# two installs never fight over it.
defer_to_homebrew() {
  command -v brew >/dev/null || return 0
  local prefix kind flag=""
  prefix=$(brew --prefix 2>/dev/null) || return 0
  if [ "$system" = macos ]; then
    kind=Caskroom
    flag=" --cask"
  else
    kind=Cellar
  fi
  [ -d "$prefix/$kind/dailies" ] || return 0
  die "Homebrew installed Dailies; run: brew $1$flag dailies"
}

# `download <asset>`: the release's asset into $work, checked against its SHA256SUMS.
download() {
  local asset=$1 url="$releases_url/download/v$version" expected actual
  if [ ! -f "$work/SHA256SUMS" ]; then
    curl -fsSL --retry 3 -o "$work/SHA256SUMS" "$url/SHA256SUMS" ||
      die "no release $version at $releases_url (or no SHA256SUMS in it)"
  fi
  say "downloading $asset"
  curl -fL --retry 3 --progress-bar -o "$work/$asset" "$url/$asset" ||
    die "couldn't download $url/$asset"
  expected=$(awk -v asset="$asset" '$2 == asset { print $1 }' "$work/SHA256SUMS")
  [ -n "$expected" ] || die "the release's SHA256SUMS has no $asset"
  if command -v sha256sum >/dev/null; then
    actual=$(sha256sum "$work/$asset" | cut -d' ' -f1)
  else
    actual=$(shasum -a 256 "$work/$asset" | cut -d' ' -f1)
  fi
  [ "$actual" = "$expected" ] || die "$asset doesn't match its checksum; nothing was installed"
}

# `put <source> <destination> <mode>`: a copy beside the destination, renamed over it, so
# a running Dailies keeps its old binary and never sees half a new one.
put() {
  local next
  next=$(mktemp "$(dirname "$2")/.$(basename "$2").XXXXXX")
  if ! { cp "$1" "$next" && chmod "$3" "$next" && mv -f "$next" "$2"; }; then
    rm -f "$next"
    die "couldn't write $2"
  fi
}

path_hint() {
  case ":$PATH:" in
    *":$bin_dir:"*) ;;
    *)
      echo "$bin_dir isn't on your PATH. Add this line to your shell's startup file" >&2
      echo "(~/.zshrc or ~/.bashrc), then open a new terminal:" >&2
      echo >&2
      echo "  export PATH=\"\$HOME/.local/bin:\$PATH\"" >&2
      ;;
  esac
}

# macOS ------------------------------------------------------------------------------------

applications_dir() {
  if [ -n "${DAILIES_APPLICATIONS_DIR:-}" ]; then
    echo "$DAILIES_APPLICATIONS_DIR"
  elif [ -w /Applications ]; then
    echo /Applications
  else
    echo "$HOME/Applications"
  fi
}

# The installed Dailies.app, if any: where applications_dir puts it, or the other place.
installed_app() {
  local dir
  for dir in "$(applications_dir)" /Applications "$HOME/Applications"; do
    if [ -d "$dir/Dailies.app" ]; then
      echo "$dir/Dailies.app"
      return
    fi
  done
}

refuse_while_running() {
  local app=$1
  if pgrep -f "^$app/Contents/MacOS/Dailies" >/dev/null 2>&1; then
    die "Dailies is running; quit it (Dailies › Quit Dailies) and run this again"
  fi
}

install_macos() {
  local major apps app old
  major=$(sw_vers -productVersion | cut -d. -f1)
  [ "$major" -ge 14 ] || die "Dailies needs macOS 14 or later, not $(sw_vers -productVersion)"
  apps=$(applications_dir)
  old=$(installed_app)
  if [ -n "$old" ]; then refuse_while_running "$old"; fi

  download "Dailies-$version.zip"
  ditto -x -k "$work/Dailies-$version.zip" "$work/new"
  [ -d "$work/new/Dailies.app" ] || die "the download has no Dailies.app"
  # curl doesn't quarantine what it downloads; a copy that came another way might be.
  xattr -dr com.apple.quarantine "$work/new/Dailies.app" 2>/dev/null || true

  say "installing Dailies $version into $apps"
  mkdir -p "$apps"
  app="$apps/Dailies.app"
  if [ -n "$old" ]; then mv "$old" "$work/old.app"; fi
  if ! mv "$work/new/Dailies.app" "$app"; then
    if [ -n "$old" ]; then mv "$work/old.app" "$old"; fi
    die "couldn't write $app"
  fi

  say "linking the dailies CLI into $bin_dir"
  mkdir -p "$bin_dir"
  ln -sfn "$app/Contents/Helpers/dailies" "$bin_dir/dailies"

  say "installed Dailies $version; open it from $apps"
  echo "It is signed with Dailies' own certificate, not notarized by Apple." >&2
  path_hint
}

uninstall_macos() {
  local app link
  app=$(installed_app)
  if [ -n "$app" ]; then
    refuse_while_running "$app"
    say "removing $app"
    rm -rf "$app"
  fi
  link="$bin_dir/dailies"
  if [ -L "$link" ]; then
    case "$(readlink "$link")" in */Dailies.app/*) rm -f "$link" ;; esac
  fi

  # A test install leaves the system's clean URLs alone.
  if [ -n "${DAILIES_APPLICATIONS_DIR:-}" ]; then
    say "uninstalled Dailies from $DAILIES_APPLICATIONS_DIR"
    return
  fi
  # Clean URLs, if they were on (ADR-0014): the LaunchAgent on port 443 and the resolver.
  if launchctl print "gui/$(id -u)/dev.dailies.clean-urls" >/dev/null 2>&1; then
    say "unloading the clean URLs agent"
    launchctl bootout "gui/$(id -u)/dev.dailies.clean-urls" || true
  fi
  if [ -f /etc/resolver/localhost ]; then
    say "removing /etc/resolver/localhost (asks for your password)"
    sudo sh -c 'rm -f /etc/resolver/localhost && dscacheutil -flushcache && killall -HUP mDNSResponder' \
      </dev/null || echo "Remove it yourself: sudo rm /etc/resolver/localhost" >&2
  fi
  rm -rf "$HOME/Library/Application Support/Dailies"
  say "uninstalled Dailies; ~/.dailies, with your sessions' worktrees and databases, stays"
}

# Linux ------------------------------------------------------------------------------------

# `exec_argument <path>`: the path as one argument of a .desktop entry's Exec: quoted, with
# the characters a quoted argument escapes, then escaped again as the key's string value.
exec_argument() {
  local argument=$1
  argument=${argument//\\/\\\\}
  argument=${argument//\"/\\\"}
  argument=${argument//\`/\\\`}
  argument=${argument//\$/\\\$}
  argument=${argument//\\/\\\\}
  argument=${argument//%/%%}
  printf '"%s"' "$argument"
}

# The libraries `ldd` can't find for the app, one per line.
missing_libraries() {
  { ldd "$1" 2>&1 || true; } | awk '/=> not found/ { print $1 }'
}

# `install_libraries <app>`: GTK 4, libadwaita and VTE, with apt where there is apt.
install_libraries() {
  local app=$1 missing packages="" library
  local said
  said=$(ldd "$app" 2>&1 || true)
  if case "$said" in *"version \`GLIBC_"*) true ;; *) false ;; esac; then
    die "this build needs glibc 2.39 or later (Ubuntu 24.04 or newer); on this system, use Homebrew (brew install ingoswaldo/tap/dailies) or build from source (scripts/install-linux)"
  fi
  missing=$(missing_libraries "$app")
  [ -n "$missing" ] || return 0
  # One line, for the messages below.
  local named
  named=$(echo "$missing" | tr '\n' ' ')
  for library in $missing; do
    case "$library" in
      libgtk-4.so.*) packages="$packages libgtk-4-1" ;;
      libadwaita-1.so.*) packages="$packages libadwaita-1-0" ;;
      libvte-2.91-gtk4.so.*) packages="$packages libvte-2.91-gtk4-0" ;;
      *) packages="" && break ;;
    esac
  done
  if [ -z "$packages" ] || ! command -v apt-get >/dev/null; then
    die "Dailies needs these libraries, which aren't installed: $named. Install GTK 4.14, libadwaita 1.5 and VTE 0.76 (for GTK 4) or later with your package manager, or use Homebrew: brew install ingoswaldo/tap/dailies"
  fi
  say "installing what Dailies needs:$packages"
  local sudo=sudo
  if [ "$(id -u)" -eq 0 ]; then sudo=""; fi
  # Not from stdin: through `curl | bash`, stdin is this script.
  # shellcheck disable=SC2086 # the packages are words
  if ! $sudo apt-get install --yes $packages </dev/null; then
    die "apt-get couldn't install them; run: sudo apt-get update && sudo apt-get install$packages"
  fi
  missing=$(missing_libraries "$app")
  [ -z "$missing" ] || die "still missing after apt-get: $(echo "$missing" | tr '\n' ' ')"
}

install_linux() {
  local arch name root data icons icon theme_paths binary
  arch=$(uname -m)
  [ "$arch" = x86_64 ] || die "the release is built for x86_64, not $arch; use Homebrew (brew install ingoswaldo/tap/dailies) or build from source (scripts/install-linux)"
  need tar
  name="dailies-$version-linux-$arch"
  download "$name.tar.gz"
  tar -xzf "$work/$name.tar.gz" -C "$work"
  root="$work/$name"
  [ -x "$root/bin/dailies-linux" ] && [ -x "$root/bin/dailies" ] || die "the download has no Dailies"
  install_libraries "$root/bin/dailies-linux"

  data="${XDG_DATA_HOME:-$HOME/.local/share}"
  say "installing Dailies $version into $bin_dir"
  mkdir -p "$bin_dir"
  for binary in dailies dailies-linux; do
    put "$root/bin/$binary" "$bin_dir/$binary" 755
  done

  mkdir -p "$data/applications"
  while IFS= read -r line; do
    case "$line" in
      Exec=*) echo "Exec=$(exec_argument "$bin_dir/dailies-linux")" ;;
      *) echo "$line" ;;
    esac
  done <"$root/share/applications/$app_id.desktop" >"$work/$app_id.desktop"
  put "$work/$app_id.desktop" "$data/applications/$app_id.desktop" 644

  icons="$root/share/icons/hicolor"
  theme_paths=$(cd "$icons" && find . -type f -name "$app_id.*" | sed 's#^\./##')
  while IFS= read -r icon; do
    mkdir -p "$data/icons/hicolor/$(dirname "$icon")"
    put "$icons/$icon" "$data/icons/hicolor/$icon" 644
  done <<<"$theme_paths"
  # A newer directory tells GTK an icon cache there is out of date.
  touch "$data/icons/hicolor"

  say "installed Dailies $version; it is in the application menu"
  path_hint
}

uninstall_linux() {
  local data binary
  data="${XDG_DATA_HOME:-$HOME/.local/share}"
  say "removing Dailies from $bin_dir and $data"
  for binary in dailies dailies-linux; do
    rm -f "$bin_dir/$binary"
  done
  rm -f "$data/applications/$app_id.desktop"
  if [ -d "$data/icons/hicolor" ]; then
    find "$data/icons/hicolor" -type f -name "$app_id.*" -delete
    touch "$data/icons/hicolor"
  fi
  say "uninstalled Dailies; ~/.dailies, with your sessions' worktrees and databases, stays"
}

main "$@"
