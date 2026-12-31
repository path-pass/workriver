#!/bin/sh
# Installs this version of workriver for this account, without sudo. It writes only
#   ~/workriver/bin                                 a link to this version's program
#   DIR/workriver.json                              the settings
#   ~/.config/systemd/user/workriver-*.service      the services (Linux)
# Run it again to go on with an install that stopped, or from a newer version to upgrade.
#   --data DIR               the directory of the data; else that of the installed services,
#                            else ~/workriver-data. Without services (a Mac) data elsewhere
#                            needs it at every run
#   --ssh NAME --join JSON   a machine that joins another's workriver: its page gives the command
set -eu
umask 077

die() { printf '%s\n' "$*" >&2; exit 1; }

# One service's unit, whole or not at all: a full disk leaves the one that was there. The login
# shell gives it the PATH and the variables a terminal has.
unit() { # NAME COMMAND [LINE]
    unit=$units/workriver-$1.service
    cat > "$unit.new" <<END && mv -f "$unit.new" "$unit"
[Unit]
Description=workriver $1 service

[Service]
ExecStart=${SHELL:-/bin/sh} -l -c "exec $bin/workriver $2 --data $data"
Restart=always
RestartSec=5
${3:-}

[Install]
WantedBy=default.target
END
}

main() {
    here=$(cd "$(dirname "$0")" && pwd -P)
    top=$(dirname "$here") units=$HOME/.config/systemd/user ssh='' join='' given=''
    bin=$top/bin installed=$units/workriver-machine.service
    data=$(sed -n 's/^ExecStart=.* --data \([^"]*\)"$/\1/p' "$installed" 2>/dev/null) || :
    was=${data:=$HOME/workriver-data}
    while [ $# -gt 0 ]; do
        [ $# -ge 2 ] || die "$1 needs a value"
        case $1 in
            --data) data=$2 given=yes ;;
            --ssh) ssh=$2 ;;
            --join) join=$2 ;;
            *) die "unknown option $1" ;;
        esac
        shift 2
    done

    # Everything that can refuse comes before anything is written.
    [ "$top" = "$(cd "$HOME/workriver" 2>/dev/null && pwd -P)" ] || die "Unpack this package in ~/workriver and run it there, not in $top. Nothing is installed."
    case $data in /*) ;; *) die "--data takes an absolute path, not $data" ;; esac
    case $bin$data in *[!A-Za-z0-9/._-]*) die "use paths of letters, digits and / . _ - only, not $bin and $data" ;; esac
    case ${ssh:+s}${join:+j} in s | j) die "--ssh and --join go together" ;; esac
    case $ssh in *[!A-Za-z0-9@._-]*) die "--ssh takes a name of letters, digits and @ . _ - only, not $ssh" ;; esac
    case "$(uname -s) $(uname -m)" in
        'Linux x86_64') build=linux-x86_64 ;;
        'Linux aarch64') build=linux-arm64 ;;
        'Darwin arm64') build=macos-arm64 ;;
        *) die "there is no program for $(uname -s) $(uname -m)" ;;
    esac
    program=$here/$build/workriver
    "$program" --version || die "The program does not run on this system. Nothing is installed."
    if [ -e "$installed" ]; then
        [ "$data" != "$was" ] || [ -e "$data/workriver.json" ] ||
            die "The installed services have their data in $data, and there is no workriver.json. Is its disk mounted? Nothing is changed."
        [ -z "$join" ] || [ ! -e "$units/workriver-data.service" ] ||
            die "This machine has a data service of its own. To join another's, end it, then paste the command again with --data and a new directory at its end. Nothing is changed.
  systemctl --user disable --now workriver-data && rm $units/workriver-data.service"
        systemctl --user show-environment >/dev/null 2>&1 ||
            die "The services of $(id -un) cannot be reached from here. Log in as $(id -un) directly, not by su, then paste the command again. Nothing is changed."
    fi
    systemctl --user show-environment >/dev/null 2>&1 || units=''
    # No unit says where the data of the install before is, and beginning other data looks like a loss.
    if [ -z "$units$given" ] && [ -L "$bin" ] && [ ! -e "$data/workriver.json" ]; then
        die "workriver is installed here already, and its data is not in $data. Paste the command again with --data and the directory you start it with at its end. Nothing is changed."
    fi
    # As the service will: it cannot ask. A unit has not the ssh-agent of a login, and a service
    # started from a terminal has. SSH_ASKPASS: nor may a host on the way ask at this terminal. What
    # a login prints, an empty line too, would be read as git's.
    if [ -n "$ssh" ]; then
        try="env ${units:+-u SSH_AUTH_SOCK }SSH_ASKPASS=false SSH_ASKPASS_REQUIRE=force ssh -n -S none -o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=10 -- $ssh true"
        [ "$($try && echo .)" = . ] ||
            die "ssh $ssh does not work without asking, or it prints something. Nothing is installed. Make this succeed and print nothing, then paste the command again:
  $try"
    fi
    if [ ! -e "$data/workriver.json" ] && [ -n "$(ls -A "$data" 2>/dev/null)" ]; then
        die "$data has files that are not this workriver's. Move them away first. Nothing is installed."
    fi
    [ -L "$bin" ] || [ ! -e "$bin" ] || die "$bin is not this workriver's link. Nothing is installed."
    if [ -n "$units" ] && systemctl --user -q is-active workriver-machine; then
        printf 'The agents on this machine start again: a turn that is running is lost. Go on? [y/N] '
        read -r answer || answer=''
        [ "$answer" = y ] || die "Nothing is changed. Paste the command again when they are idle."
    fi

    # It refuses, and writes nothing, when the settings there are another machine's.
    new=''
    if [ -n "$join" ]; then
        "$program" init --data "$data" --ssh "$ssh" --join "$join" >/dev/null
    elif [ ! -e "$data/workriver.json" ]; then
        "$program" init --data "$data" --name "$(uname -n)" >/dev/null
        new=yes
    fi
    services='data machine' account="$bin/workriver account password $(id -un) --data $data"
    ! grep -q '"ssh" *:' "$data/workriver.json" || services=machine account=''

    chmod 700 "$top" # what runs here is for this account alone to change
    ln -sfn "$here/$build" "$bin"
    if [ -z "$units" ]; then
        printf 'Installed. Start it with:\n'
        [ -z "$account" ] || printf '  %s\n' "$bin/workriver serve --data $data"
        printf '  %s\n' "$bin/workriver machine --data $data"
        [ -z "$account" ] || printf 'Then set the password of the page:\n  %s\n' "$account"
        return
    fi
    mkdir -p "$units"
    # TERM would tell each sidecar to close its agent, as a hand does. Killed, it starts again.
    unit machine machine KillSignal=SIGKILL
    [ -z "$account" ] || unit data serve
    systemctl --user daemon-reload
    for s in $services; do
        systemctl --user -q enable "workriver-$s"
        systemctl --user restart "workriver-$s"
    done
    loginctl enable-linger 2>/dev/null || printf 'To start it with the computer, run once:\n  sudo loginctl enable-linger %s\n' "$(id -un)"
    sleep 3
    for s in $services; do
        systemctl --user -q is-active "workriver-$s" || {
            journalctl --user -u "workriver-$s" -n 5 --no-pager -o cat
            die "workriver-$s does not run"
        }
        printf 'workriver-%s: running\n' "$s"
    done
    [ -n "$account" ] || return 0
    if [ -n "$new" ] && [ -t 0 ]; then
        printf 'Choose the password of the page, at least 15 characters. The account is %s.\n' "$(id -un)"
        for _ in 1 2 3; do ! $account || return 0; done
    fi
    printf 'To set the password of the page:\n  %s\n' "$account"
}

main "$@"
