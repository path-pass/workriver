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

quoted() { printf "'%s'" "$(printf %s "$1" | sed "s/'/'\\\\''/g")"; } # one word of a command to paste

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
    here=$(cd -P "$(dirname "$0")" && pwd -P)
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
    [ "$top" = "$(cd -P "$HOME/workriver" 2>/dev/null && pwd -P)" ] || die "Unpack this package in ~/workriver and run it there, not in $top. Nothing is installed."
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
    # Only the new program knows whether it would change the format of the data, which no older one
    # can open then. It answers by its status: silence, or a program that was killed, is no answer.
    question='' yes=y status=0
    formats=$("$program" check-data --data "$data") || status=$?
    case $status in
        0) ;;
        3) # The copy is of the real path: of a link, cp takes the link alone. Without -P, cd takes
            # `link/..` for the folder that holds the link, and that is not where the services go.
            real=$(cd -P "$data" && pwd -P) || die "$data cannot be entered. Nothing is changed."
            for file in workriver.sqlite output.sqlite; do
                [ ! -L "$real/$file" ] ||
                    die "This version changes the format of the data, and $real/$file is a link. A copy of the directory would hold the link alone, and there would be no way back. Nothing is changed."
            done
            from=${formats#*: version }
            copy=$real-database-${from%%[!0-9]*}-$(date +%Y%m%d-%H%M%S)
            cp='cp -Rp' stop='systemctl --user stop workriver-machine workriver-data'
            [ "$(uname -s)" != Darwin ] || cp='cp -cRp' # a clone: it takes no room
            [ -n "$units" ] || stop='Press Ctrl+C in the windows of `serve` and `machine`. Start `machine` alone once more and stop it: that ends the agents.'
            [ "$(readlink "$bin")" != "$here/$build" ] || formats="$formats
This version is installed here already; this change is still to come."
            yes=yes # in full: the `y` that lets the agents start again is never this one
            question="This version changes the format of the data in $real:
$formats
A workriver that knows only the old format cannot open them then. The only way back is a copy made before, and going
back loses all that is recorded after the copy. Copy or not, a running turn is lost when workriver starts again.

To make a copy, answer n and stop workriver, on joined machines too:
  $stop
Then run this. It says what still runs; if it goes on saying so, restart the computer and stop workriver again.
  $program check-data --data $(quoted "$real") --stopped && mkdir -m 700 $(quoted "$copy") && $cp $(quoted "$real") $(quoted "$copy/unfinished") && mv $(quoted "$copy/unfinished") $(quoted "$copy/data") && echo \"The copy is complete.\"
If it stops before \"The copy is complete.\", nothing of yours has changed: paste nothing more until you know why.
After it, paste the command that brought you here once more, and answer yes. Keep the copy. To go back, start an agent
yourself with the skill workriver-recover. It can go back on one computer only, not when machines have joined it.

Answer yes, in full, once you have seen \"The copy is complete.\", or if you want no copy. " ;;
        *) die "${formats:+$formats
}This version cannot open the data in $data, or cannot tell. Nothing is changed." ;;
    esac
    if [ -z "$question" ] && [ -n "$units" ] && systemctl --user -q is-active workriver-machine; then
        question='The agents on this machine start again: a turn that is running is lost. '
    fi
    if [ -n "$question" ]; then
        printf '%sGo on? [%s/N] ' "$question" "$yes"
        read -r answer || answer=''
        case $answer in
            "$yes") ;;
            y) die "This question takes yes in full. Nothing is changed. Paste the command again when you are ready." ;;
            *) die "Nothing is changed. Paste the command again when you are ready." ;;
        esac
    fi

    new='' upgrade=''
    [ -e "$data/workriver.json" ] || new=yes
    [ -n "$new" ] || [ ! -L "$bin" ] || upgrade=yes
    # It refuses, and writes nothing, when the settings there are another machine's.
    if [ -n "$join" ]; then
        "$program" init --data "$data" --ssh "$ssh" --join "$join" >/dev/null
    elif [ -n "$new" ]; then
        "$program" init --data "$data" --name "$(uname -n)" >/dev/null
    fi
    services='data machine' both='`serve` and `machine` are both' account="$bin/workriver account password $(id -un) --data $data"
    ! grep -q '"ssh" *:' "$data/workriver.json" || services=machine both='`machine` is' account=''

    chmod 700 "$top" # what runs here is for this account alone to change
    ln -sfn "$here/$build" "$bin"
    if [ -z "$units" ]; then
        printf 'Installed. Start it with:\n'
        [ -z "$account" ] || printf '  %s\n' "$bin/workriver serve --data $data"
        printf '  %s\n' "$bin/workriver machine --data $data"
        [ -z "$account" ] || printf 'Then set the password of the page:\n  %s\n' "$account"
        [ -z "$upgrade" ] || printf 'What runs now keeps its version until %s stopped with Ctrl+C and started again.\n' "$both"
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
