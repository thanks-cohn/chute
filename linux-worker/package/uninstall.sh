#!/usr/bin/env bash
set -euo pipefail
source_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
source "$source_dir/install-common.sh"
[[ $# == 0 ]] || die 'Usage: ./uninstall.sh'
if [[ -e $unit || -L $unit ]]; then
    owned_unit || die 'Existing unit is not owned by this installer.'
    user_manager || die 'Use the systemd user session that owns the installation.'
    unit_is_selected || die 'Another unit overrides Chutey Linux.'
    systemctl --user disable --now "$unit_name"
    rm -- "$unit"
    systemctl --user daemon-reload
elif owned_program && known_current; then
    root=${CHUTE_HOME:-"$HOME/Chute"}
    if [[ -f $settings/storage && ! -L $settings/storage ]]; then root=$(<"$settings/storage"); fi
    if CHUTE_HOME="$root" "$program/current/chutey-worker" status >/dev/null 2>&1; then
        die 'Stop the foreground Worker before uninstalling.'
    fi
fi
for command in chutey-worker chutey-qualify; do
    if [[ -L $bin/$command && $(readlink -- "$bin/$command") == "$program/current/$command" ]]; then
        rm -- "$bin/$command"
    fi
done
if [[ -e $program || -L $program ]]; then
    owned_program || die 'Unrecognized program path.'
    for pointer in current previous; do
        if [[ -L $program/$pointer && $(readlink -- "$program/$pointer") =~ ^releases/[a-f0-9]{64}[.][a-f0-9]{64}$ ]]; then
            rm -- "$program/$pointer"
        fi
    done
    if [[ -d $program/releases && ! -L $program/releases ]]; then
        for directory in "$program"/releases/*; do
            [[ -d $directory && ! -L $directory &&
                ${directory##*/} =~ ^[a-f0-9]{64}[.][a-f0-9]{64}$ ]] || continue
            rm -f -- "$directory/chutey-worker" "$directory/chutey-qualify"
            rmdir -- "$directory" 2>/dev/null || true
        done
        rmdir -- "$program/releases" 2>/dev/null || true
    fi
    # Leave the ownership marker with any remaining files the user placed here.
    if [[ $(find "$program" -mindepth 1 -maxdepth 1 -printf x | wc -c) == 1 ]]; then
        rm -- "$program/owner"
        rmdir -- "$program"
    fi
fi
printf 'Uninstalled Chutey Linux program files. Basket, configuration and reliability records retained.\n'
