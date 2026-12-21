#!/usr/bin/env bash
# Sourced by the installer and uninstaller.
set -euo pipefail
umask 077

die() { printf 'chutey: %s\n' "$*" >&2; exit 1; }
[[ $(id -u) != 0 ]] || die 'Run as your ordinary Desktop user.'
[[ $(uname -s)-$(uname -m) == Linux-x86_64 ]] || die 'This package targets Linux x86-64.'
[[ ${HOME:-} == /* ]] || die 'HOME must be absolute.'
data=${XDG_DATA_HOME:-"$HOME/.local/share"}
config=${XDG_CONFIG_HOME:-"$HOME/.config"}
program=$data/chutey-linux
settings=$config/chutey-linux
bin=${CHUTE_BIN_DIR:-"$HOME/.local/bin"}
unit_dir=$config/systemd/user
unit=$unit_dir/chutey-linux.service
unit_name=chutey-linux.service
marker=chutey-linux-install-v1

safe_absolute() {
    [[ $1 == /* && $1 != *$'\n'* && $1 != *$'\r'* && $1 != *$'\t'* ]]
}

for directory in "$data" "$config" "$bin"; do
    safe_absolute "$directory" || die 'Paths must be absolute and free of control characters.'
done

mkdir -p -- "$settings"
[[ -d $settings && ! -L $settings && -O $settings ]] || die 'Unsafe settings directory.'
[[ ! -L $settings/installer.lock ]] || die 'Unsafe installer lock.'
exec 9>"$settings/installer.lock"
flock -n 9 || die 'Another installation operation is running.'

owned_program() {
    [[ -d $program && ! -L $program && -O $program && -f $program/owner &&
        ! -L $program/owner && $(<"$program/owner") == "$marker" ]]
}

owned_unit() {
    [[ -f $unit && ! -L $unit && -O $unit &&
        $(head -n 1 -- "$unit") == "# $marker" ]]
}

known_current() {
    [[ -L $program/current ]] || return 1
    local target
    target=$(readlink -- "$program/current")
    [[ $target =~ ^releases/[a-f0-9]{64}[.][a-f0-9]{64}$ &&
        -d $program/$target && ! -L $program/$target ]]
}

user_manager() {
    command -v systemctl >/dev/null && systemctl --user show-environment >/dev/null 2>&1
}

unit_is_selected() {
    [[ $(systemctl --user show -p FragmentPath --value "$unit_name") == "$unit" ]]
}

atomic_link() {
    local target=$1 link=$2 scratch
    scratch=$(mktemp -d -- "$(dirname -- "$link")/.chutey-link.XXXXXXXX")
    ln -s -- "$target" "$scratch/link"
    mv -Tf -- "$scratch/link" "$link"
    rmdir -- "$scratch"
}
