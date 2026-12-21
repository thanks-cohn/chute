#!/usr/bin/env bash
set -euo pipefail
source_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
source "$source_dir/install-common.sh"

mode=service
case ${1:-} in
    '') ;;
    --manual) mode=manual ;;
    --help) printf 'Usage: ./install.sh [--manual]\n'; exit 0 ;;
    *) die 'Usage: ./install.sh [--manual]' ;;
esac
[[ $# -le 1 ]] || die 'Usage: ./install.sh [--manual]'
(cd -- "$source_dir" && sha256sum -c --quiet SHA256SUMS) || die 'Package checksums failed.'
if [[ $mode == service ]]; then
    user_manager || die 'systemd user manager unavailable. Use ./install.sh --manual.'
fi

if [[ -e $program || -L $program ]]; then
    owned_program || die 'Unrecognized program path. Move it aside or choose another XDG_DATA_HOME.'
fi
if [[ -e $unit || -L $unit ]]; then
    owned_unit || die 'Existing service unit is not owned by Chutey Linux.'
    [[ $mode == service ]] || die 'Use a normal upgrade for a systemd installation.'
    unit_is_selected || die 'Another configuration overrides this unit.'
fi
for command in chutey-worker chutey-qualify; do
    if [[ -e $bin/$command || -L $bin/$command ]]; then
        [[ -L $bin/$command && $(readlink -- "$bin/$command") == "$program/current/$command" ]] ||
            die "Existing $command is already installed by another source."
    fi
done

root=${CHUTE_HOME:-"$HOME/Chute"}
if [[ -e $settings/storage || -L $settings/storage ]]; then
    [[ -f $settings/storage && ! -L $settings/storage && -O $settings/storage ]] ||
        die 'Unsafe stored basket configuration.'
    previous_root=$(<"$settings/storage")
    [[ -z ${CHUTE_HOME:-} || $root == "$previous_root" ]] ||
        die 'Selected CHUTE_HOME differs from the installed basket.'
    root=$previous_root
fi
safe_absolute "$root" || die 'CHUTE_HOME requires an absolute path without control characters.'
parent=$(dirname -- "$root")
[[ -d $parent && $(realpath -e -- "$parent") == "$parent" && $root != / && ! -L $root ]] ||
    die 'CHUTE_HOME requires a canonical existing parent and a real basket directory.'
[[ ! -e $root || ( -d $root && -O $root ) ]] || die 'Basket must be a directory owned by this user.'
export CHUTE_HOME=$root

if [[ $mode == service ]] && systemctl --user is-active --quiet chute.service; then
    die 'The legacy chute.service is active. Stop it yourself after backing up the basket.'
fi
diagnostic=$("$source_dir/chutey-worker" doctor)
case $diagnostic in
    *'"status":"port_conflict"'*) die 'Port 17891 is already occupied. Check the listener before retrying.' ;;
    *'"status":"ready"'*)
        [[ $mode == service ]] && owned_unit && unit_is_selected ||
            die 'An existing Worker is running outside the managed unit. Stop it before installing.'
        pid=$(systemctl --user show -p MainPID --value "$unit_name")
        "$source_dir/chutey-worker" status --expect-pid "$pid" >/dev/null ||
            die 'The fixed port belongs to a different process.'
        ;;
esac
if [[ ( -e $root/queue.json || -d $root/history ) && ! -f $root/linux-worker-v1/basket.sqlite3 ]]; then
    die 'Legacy data found. Back up CHUTE_HOME, run ./chutey-worker migrate --dry-run, then explicitly run migrate --import.'
fi

if [[ ! -e $program ]]; then
    mkdir -p -- "$data"
    mkdir -- "$program"
    printf '%s\n' "$marker" > "$program/owner"
fi
mkdir -p -- "$program/releases" "$bin"
[[ ! -L $program/releases && -O $program/releases ]] || die 'Unsafe release directory.'
if [[ -e $program/current || -L $program/current ]]; then
    known_current || die 'Existing program pointer is not recognized.'
fi
old_release=
if known_current; then old_release=$(readlink -- "$program/current"); fi
worker_hash=$(sha256sum < "$source_dir/chutey-worker" | cut -d ' ' -f 1)
harness_hash=$(sha256sum < "$source_dir/chutey-qualify" | cut -d ' ' -f 1)
release=releases/$worker_hash.$harness_hash
scratch=$(mktemp -d -- "$program/.install.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
if [[ -e $program/$release || -L $program/$release ]]; then
    [[ -d $program/$release && ! -L $program/$release &&
        -f $program/$release/chutey-worker && ! -L $program/$release/chutey-worker &&
        -f $program/$release/chutey-qualify && ! -L $program/$release/chutey-qualify &&
        $(sha256sum < "$program/$release/chutey-worker" | cut -d ' ' -f 1) == "$worker_hash" &&
        $(sha256sum < "$program/$release/chutey-qualify" | cut -d ' ' -f 1) == "$harness_hash" ]] ||
        die 'An installed release failed verification.'
else
    mkdir -- "$scratch/release"
    install -m 0755 -- "$source_dir/chutey-worker" "$source_dir/chutey-qualify" "$scratch/release/"
    mv -T -- "$scratch/release" "$program/$release"
fi

if [[ $mode == service ]]; then
    mkdir -p -- "$unit_dir"
    if owned_unit; then
        cp -- "$unit" "$scratch/previous-unit"
        systemctl --user stop "$unit_name"
    fi
    # systemd quotes, escapes and specifier expansion are separate from shell quoting.
    escape_unit() {
        local value=${1//\\/\\\\}
        value=${value//\"/\\\"}
        printf '%s' "${value//%/%%}"
    }
    executable=$(escape_unit "$program/current/chutey-worker")
    root_escaped=$(escape_unit "$root")
    unit_stage=$(mktemp -- "$unit_dir/.chutey-unit.XXXXXXXX")
    while IFS= read -r line; do
        case $line in
            'ExecStart=@START@') printf 'ExecStart=:"%s" serve\n' "$executable" ;;
            'ExecStartPost=@READY@') printf 'ExecStartPost=:"%s" status --wait-seconds 12\n' "$executable" ;;
            'Environment=@STORAGE@') printf 'Environment="CHUTE_HOME=%s"\n' "$root_escaped" ;;
            *) printf '%s\n' "$line" ;;
        esac
    done < "$source_dir/chutey-linux.service.in" > "$unit_stage"
    mv -Tf -- "$unit_stage" "$unit"
fi

atomic_link "$release" "$program/current"
if [[ $mode == service ]]; then
    if ! (systemctl --user daemon-reload && unit_is_selected &&
        (systemctl --user reset-failed "$unit_name" >/dev/null 2>&1 || true)) ||
        ! (systemctl --user enable --now "$unit_name" &&
            pid=$(systemctl --user show -p MainPID --value "$unit_name") &&
            "$program/current/chutey-worker" status --expect-pid "$pid"); then
        if unit_is_selected; then systemctl --user stop "$unit_name" || true; fi
        if [[ -n $old_release ]]; then
            atomic_link "$old_release" "$program/current"
        else
            rm -- "$program/current"
        fi
        if [[ -f $scratch/previous-unit ]]; then
            mv -Tf -- "$scratch/previous-unit" "$unit"
            systemctl --user daemon-reload
            systemctl --user start "$unit_name" || true
        else
            if unit_is_selected; then systemctl --user disable "$unit_name" || true; fi
            rm -- "$unit"
            systemctl --user daemon-reload
        fi
        die "Service startup failed. Check journalctl --user -u $unit_name."
    fi
fi

if [[ -n $old_release && $old_release != "$release" ]]; then
    atomic_link "$old_release" "$program/previous"
fi
settings_stage=$(mktemp -- "$settings/.storage.XXXXXXXX")
printf '%s\n' "$root" > "$settings_stage"
mv -Tf -- "$settings_stage" "$settings/storage"
for command in chutey-worker chutey-qualify; do
    atomic_link "$program/current/$command" "$bin/$command"
done
printf 'Installed in %s\n' "$program"
printf 'Basket %s\n' "$root"
if [[ $mode == manual ]]; then
    printf 'Start with CHUTE_HOME=%q %q serve\n' "$root" "$bin/chutey-worker"
fi
