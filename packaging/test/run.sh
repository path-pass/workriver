#!/usr/bin/env bash
# The installer with the program itself, on machines of its own: `hub`, the always-on machine, and
# `work`, which joins it over ssh, are two containers with systemd on a network without a way out.
# The commands are those a user pastes. Needs docker and jq; everything it makes is removed at its end.
# usage: packaging/test/run.sh PROGRAM   (the release build for Linux, of docker's processor)
set -euo pipefail
here=$(cd -- "$(dirname -- "$0")" && pwd)
id=workriver-install-$$
tmp=$(mktemp -d)
end() {
    code=$?
    set +e # what was not made yet is not there to remove
    if [ $code != 0 ]; then
        for m in hub work; do
            echo "--- the services of $m"
            docker exec "$id-$m" journalctl --no-pager -o cat -n 40 _SYSTEMD_USER_UNIT=workriver-data.service + _SYSTEMD_USER_UNIT=workriver-machine.service
        done
    fi
    docker rm -f "$id-hub" "$id-work" >/dev/null
    docker network rm "$id" >/dev/null
    docker rmi "$id" >/dev/null
    rm -rf -- "$tmp"
    exit $code
} >&2 2>/dev/null
trap end EXIT

fail() { echo "FAILED  $*" >&2; exit 1; }
ok() { echo "ok  ${SECONDS}s  $*"; }
within() { # SECONDS WHAT COMMAND...
    local by=$((SECONDS + $1)) what=$2
    shift 2
    until "$@" >/dev/null 2>&1; do
        [ $SECONDS -lt $by ] || fail "$what"
        sleep 0.3
    done
    ok "$what"
}
on() { docker exec -i -u me "$id-hub" ssh "$@"; } # [-tt] MACHINE COMMAND, as its user logs in

# What a run of release.yml builds, and what it says at its end.
"$here/commit.sh"
crate=$here/../../crates/workriver
cp "$crate/tests/entry/__fixtures__/claude.cjs" "$crate"/src/store/__fixtures__/{main,output}-schema-1.sql "$here"/{Dockerfile,first.cjs} "$tmp"
docker build -q -t "$id" "$tmp" >/dev/null
docker run --rm -u me -e HOME=/home/me --network none -v "$here/../..:/repo:ro" "$id" /repo/packaging/test/pack.sh

# The package, three times with the same program. In version 3 `check-data` ends as `~/says` has it,
# where there is one: a program that fails or is killed.
case $(docker run --rm "$id" uname -m) in x86_64) build=linux-x86_64 ;; *) build=linux-arm64 ;; esac
for v in 1 2 3; do
    mkdir -p "$tmp/$v/$build"
    cp "$here/../install.sh" "$tmp/$v/"
    cp "$1" "$tmp/$v/$build/workriver"
    if [ $v = 3 ]; then
        mv "$tmp/3/$build/workriver" "$tmp/3/$build/real"
        cat >"$tmp/3/$build/workriver" <<'END'
#!/bin/sh
case $* in check-data*) [ ! -e ~/says ] || exit "$(cat ~/says)" ;; esac
exec "$(dirname "$(readlink -f "$0")")/real" "$@"
END
        chmod 755 "$tmp/3/$build/workriver"
    fi
    COPYFILE_DISABLE=1 tar --no-xattrs -czf "$tmp/$v.tar.gz" -C "$tmp" "$v"
done
docker network create --internal "$id" >/dev/null
for m in hub work; do
    docker run -d --name "$id-$m" --hostname "$m" --network "$id" --network-alias "$m" \
        --privileged --cgroupns=private --tmpfs /run --tmpfs /tmp:exec "$id" >/dev/null
done
for v in 1 2 3; do docker cp -q "$tmp/$v.tar.gz" "$id-hub:/srv/"; done
within 60 'both machines let their user in' eval 'on hub true && on work true'

# What the installer may write, and which processes run.
state() { on "$1" 'ls -A ~ ~/workriver ~/workriver-data; readlink ~/workriver/bin; cat ~/workriver-data/workriver.json ~/.config/systemd/user/*.service; systemctl --user show -p MainPID workriver-data workriver-machine' 2>/dev/null | grep -v sqlite; }
refuses() { # MACHINE WORDS COMMAND: it fails, says so, and changes nothing
    local before said
    before=$(state "$1")
    ! said=$(on "$1" "$3" 2>&1) || fail "not refused: $3"
    [[ $said == *"$2"* ]] || fail "$3 said: $said"
    [ "$(state "$1")" = "$before" ] || fail "changed by $3: $before -- $(state "$1")"
    ok "refused: $2"
}
get() { echo "mkdir -p -m 700 ~/workriver && curl -fsS file:///srv/$1.tar.gz | tar xz -C ~/workriver && ~/workriver/$1/install.sh"; }
pid() { on "$1" "systemctl --user show -P MainPID workriver-$2"; }
runs() { on "$1" "readlink /proc/\$(systemctl --user show -P MainPID workriver-$2)/exe | grep -qx /home/me/workriver/$3/$build/workriver"; }

# The always-on machine: a download cut short, what refuses, and the command as pasted.
on hub "head -c 3000000 /srv/1.tar.gz > /tmp/cut; mkdir -p ~/workriver; tar xz -C ~/workriver < /tmp/cut && ~/workriver/1/install.sh" >/dev/null 2>&1 && fail 'a cut download ran'
on hub 'test ! -e ~/workriver-data && test ! -e ~/workriver/bin' || fail 'a cut download wrote'
ok 'a download cut short runs nothing'
on hub 'tar xz -C ~/workriver < /srv/1.tar.gz'
try=/home/me/workriver/1/install.sh
refuses hub 'an absolute path' "$try --data data"
refuses hub 'go together' "$try --ssh always-on"
refuses hub 'does not work without asking' "$try --ssh nowhere --join '{}'"
on work 'sed -i "1i echo" ~/.bashrc'
refuses hub 'does not work without asking' "$try --ssh work --join '{}'"
on work 'sed -i 1d ~/.bashrc'
refuses hub 'letters, digits' "$try --ssh 'a b' --join '{}'"
refuses hub 'Unpack' 'mkdir -p /tmp/w && tar xz -C /tmp/w < /srv/1.tar.gz && /tmp/w/1/install.sh'
agent='ssh-agent sh -c "ssh-add -q ~/.ssh/id_ed25519 && \"\$@\"" -'
refuses hub '  env -u SSH_AUTH_SOCK SSH_ASKPASS=false ' "$agent $try --ssh by-agent --join '{}'"
on hub 'mkdir -m 700 ~/workriver-data && touch ~/workriver-data/old'
refuses hub 'has files that are not' "$try"
on hub 'rm -r ~/workriver-data; mkdir ~/workriver/bin'
refuses hub 'is not this workriver' "$try"
on hub 'rmdir ~/workriver/bin; echo "export https_proxy=http://proxy.invalid:3128" >> ~/.profile'
password='synthetic fixture phrase'
said=$(printf '%s\n' "$password" "$password" | on -tt hub "$(get 1)" 2>&1) || fail "the install: $said"
for words in 'workriver-data: running' 'workriver-machine: running' 'Account «me» created.'; do
    [[ $said == *"$words"* ]] || fail "no '$words' in: $said"
done
[[ $said != *enable-linger* ]] || fail "the start with the computer was refused: $said"
for s in data machine; do runs hub $s 1 || fail 'another program runs'; done
[ "$(on hub 'umask; stat -c %a ~/workriver ~/.config/systemd/user/*.service' | xargs)" = '0002 700 600 600' ] || fail 'another account of the group may write'
on hub "tr '\\0' '\\n' < /proc/$(pid hub machine)/environ | grep -qx https_proxy=http://proxy.invalid:3128" || fail 'the service has not what a login has'
ok 'the always-on machine is installed, and its services have what a login has'

# The page's own requests: a manager on the always-on machine, and the machine that joins.
api() { on hub "curl -sS --fail-with-body 'http://127.0.0.1:47820/api/$1' -H 'Authorization: Bearer ${token:-}' -H 'Content-Type: application/json' ${2:+-d $(printf %q "$2")}"; }
token=$(api sign-in "{\"name\":\"me\",\"password\":\"$password\"}" | jq -r .token)
machine=$(api machines | jq -r '.items[0].id')
found=$(api "machines/$machine/harnesses" '{"programs":[{"harness":"claude"}]}' | jq -r .request)
api "machines/$machine/harnesses" "{\"confirm\":\"$found\"}" >/dev/null
project=$(api projects '{"title":"notes","manager":{"harness":"claude"},"lead":{"harness":"claude"}}' | jq -r .project.id)
idle() { api "agents?project=$project&state=live" | jq -e ".items[] | select(.role == \"manager\" and .state == \"idle\" and .generation == $1)"; }
within 60 'an agent works there' idle 1

new=01939f5a-0000-7000-8000-0000000000b1
api machines "{\"id\":\"$new\",\"name\":\"work\"}" >/dev/null
join="{\"machine_id\":\"$new\",\"socket\":$(api machines | jq .socket)}"
from_hub() { echo "mkdir -p -m 700 ~/workriver && ssh always-on 'tar cz -C /home/me/workriver $1' | tar xz -C ~/workriver && ~/workriver/$1/install.sh --ssh always-on --join '$join'"; }
connected() { [ "$(api machines | jq ".items[] | select(.id == \"$new\").connected")" = "$1" ]; }
said=$(on work "$(from_hub 1)" 2>&1) || fail "the join: $said"
[[ $said == *'workriver-machine: running'* && $said != *enable-linger* ]] || fail "$said"
within 60 'the working machine is installed from the always-on one, and connected' connected true

# It comes back by itself, and nobody logs in there.
docker stop "$id-work" >/dev/null
within 60 'it is turned off' connected false
docker start "$id-work" >/dev/null
within 90 'it is connected again after a restart of the machine' connected true
old=$(pid work machine)
on work "kill -KILL $old"
within 30 'and its killed service is another process' eval "p=\$(pid work machine); [ \$p != 0 ] && [ \$p != $old ] && connected true"

# Again: nothing without a yes; the next version with it, with the agents started again.
refuses hub 'Nothing is changed' "echo n | $try"
refuses hub 'Nothing is changed' "$(get 1) </dev/null"
refuses hub 'not by su' "echo y | env -u XDG_RUNTIME_DIR -u DBUS_SESSION_BUS_ADDRESS $try"
refuses hub 'a data service of its own' "echo y | $try --data /home/me/b --ssh always-on --join '$join'"
refuses work 'says something else' "echo y | $(from_hub 1 | sed "s/$new/${new%1}2/; s/.*&& //")"
said=$(on hub "$(get 2 | sed 's/ && [^&]*$//') && echo y | ~/workriver/2/install.sh" 2>&1) || fail "the upgrade: $said"
for s in data machine; do runs hub $s 2 || fail "the upgrade: $said"; done
within 60 'the upgrade runs the next version, with its agent back' idle 2
said=$(on work "$(from_hub 2 | sed 's/&& \([^&]*\)$/\&\& echo y | \1/')" 2>&1) || fail "the upgrade: $said"
runs work machine 2 || fail "the upgrade: $said"
within 60 'also on the working machine, by the command of its join' connected true

# What cannot be told is never taken for no change of the data's format.
on hub "$(get 3 | sed 's/ && [^&]*$//')"
next=/home/me/workriver/3/install.sh
for says in 1 2 137; do
    on hub "echo $says > ~/says"
    refuses hub 'or cannot tell. Nothing is changed' "echo yes | $next"
done
on hub 'rm ~/says'

# While the data service runs, no command copies its data.
! said=$(on hub "${next%/*}/$build/workriver check-data --data ~/workriver-data --stopped" 2>&1) || fail "the data service runs: $said"
[[ $said == *'(`serve`)'* ]] || fail "the data service is not named: $said"

# A version that changes the format: the data are at version 1, with all that is recorded. The agent
# runs on, and the data service does not: it would bring them to the newest version by itself.
on hub 'systemctl --user stop workriver-data && node --no-warnings /srv/first.cjs ~/workriver-data'
refuses hub 'Nothing is changed' "echo n | $next"
refuses hub 'takes yes in full. Nothing is changed' "echo y | $next"
refuses hub 'changes the format of the data in /home/me/workriver-data:' "$next </dev/null"
printed() { # sets what it prints to stop workriver, and to copy the data
    said=$(on hub "$next </dev/null" 2>/dev/null) || :
    [ "$(grep -o 'Go on?' <<<"$said" | wc -l)" -eq 1 ] || fail "not one question: $said"
    stop=$(sed -n '/on joined machines too:$/{n;p;}' <<<"$said")
    copy=$(grep '^  .* check-data .* --stopped && ' <<<"$said") || fail "no command that copies: $said"
}
uncopied() { # WHAT: the command that copies fails, and does not say that it did not
    ! said=$(on hub "$copy" 2>&1) || fail "$1: $said"
    [[ $said != *complete* ]] || fail "$1: $said"
}
printed
[[ $said == *'workriver.sqlite: version 1, to be '* ]] || fail "$said"
uncopied 'a copy while an agent runs'
[[ $said == *'(`machine`)'*'agent '* ]] || fail "who still runs: $said"
on hub '! ls -d ~/workriver-data-database-* 2>/dev/null' || fail 'a copy while an agent runs'
on hub "$stop"
on hub 'touch ~/workriver-data/closed && chmod 0 ~/workriver-data/closed'
uncopied 'a copy with a file that cannot be read'
on hub 'rm -f ~/workriver-data/closed'
uncopied 'a second copy by the same name'
sleep 1
printed
said=$(on hub "$copy" 2>&1) || fail "the copy: $said"
[[ $said == *$'\nThe copy is complete.' ]] || fail "the copy: $said"
uncopied 'a third copy by the same name'
on hub 'cd ~/workriver-data-database-1-*/data && for f in workriver.json workriver.sqlite output.sqlite; do cmp $f ~/workriver-data/$f || exit 1; done && test "$(find . | sort)" = "$(cd ~/workriver-data && find . | sort)"' || fail 'the copy is another'
said=$(on hub "echo yes | $next" 2>&1) || fail "after the copy: $said"
[[ $(on hub 'readlink ~/workriver/bin') == /home/me/workriver/3/* ]] || fail "after the copy: $said"
within 60 'a version that changes the format of the data is installed after a copy, with the agent back' idle 3
said=$(on hub "$next </dev/null" 2>/dev/null) || :
[[ $said == *'The agents on this machine start again'* && $said != *format* ]] || fail "the service has not changed the data: $said"

# Data elsewhere stays there: an upgrade's command does not say where it is.
on work 'mkdir ~/disk && systemctl --user stop workriver-machine && mv ~/workriver-data ~/disk/data'
refuses work 'Is its disk mounted' /home/me/workriver/2/install.sh
said=$(on work "$try --data /home/me/disk/data --ssh always-on --join '$join'" 2>&1) || fail "other data: $said"
said=$(on work 'echo y | ~/workriver/2/install.sh' 2>&1) || fail "the upgrade does not find the data: $said"
on work 'test ! -e ~/workriver-data' || fail 'the upgrade went to other data'
runs work machine 2 || fail "the upgrade: $said"
within 60 'an upgrade keeps the directory of the data' connected true

# Nothing told an agent to end, as a close by hand does; its control is a unit without KillSignal.
on hub 'test ! -e ~/.local/bin/termed' || fail 'an agent was sent TERM'
on hub 'sed -i /KillSignal/d ~/.config/systemd/user/workriver-machine.service && systemctl --user daemon-reload && systemctl --user restart workriver-machine'
within 30 'no agent was sent TERM; without KillSignal=SIGKILL it is' on hub 'test -e ~/.local/bin/termed'

# Without systemd the commands that start it are printed, and they do. Started from a terminal, it
# has the ssh-agent that a unit has not. Nobody starts a service again there: an upgrade says what
# has to be, and only an upgrade does.
docker run --rm -i -u me -e HOME=/home/me --network "$id" "$id" bash -euc '
    mkdir ~/workriver && tar xz -C ~/workriver && ~/workriver/1/install.sh | tee /tmp/said
    for s in serve machine; do grep -qx "  /home/me/workriver/bin/workriver $s --data /home/me/workriver-data" /tmp/said; done
    [[ $(</tmp/said) != *"keeps its version"* ]]
    test ! -e ~/.config && grep -E "^  .* (serve|machine) --data " /tmp/said | while read -r line; do $line > /tmp/out 2>&1 & done
    n=0; until (echo > /dev/tcp/127.0.0.1/47820) 2>/dev/null; do sleep 0.3; [ $((++n)) -lt 100 ]; done
    '"$agent"' ~/workriver/1/install.sh --data ~/joined --ssh by-agent --join "$1" > /tmp/said
    grep "machine --data /home/me/joined$" /tmp/said
    [[ $(</tmp/said) != *"keeps its version"* ]]
    '"$agent"' ~/workriver/1/install.sh --data ~/joined --ssh by-agent --join "$1" > /tmp/said
    grep "keeps its version until .machine. is stopped" /tmp/said
    ! ~/workriver/1/install.sh --data ~/other --ssh by-agent --join "$1" 2> /tmp/said
    grep "^  env SSH_ASKPASS=false " /tmp/said' - "$join" < "$tmp/1.tar.gz" >/dev/null || fail 'without systemd'
ok 'without systemd it prints how to start, and joins with the ssh-agent of a login'

# There no unit says where the data is. Data elsewhere: a run without --data, the next version's or
# a join, does not begin other data in the default directory, not even beside old files there.
docker run --rm -i -u me -e HOME=/home/me --network "$id" "$id" bash -euc '
    mkdir ~/workriver && tar xz -C ~/workriver && ~/workriver/1/install.sh --data ~/disk && cp -r ~/workriver/1 ~/workriver/2
    state() { ls -AR ~; readlink ~/workriver/bin; cat ~/disk/workriver.json; }
    refused() {
        before=$(state)
        ! ~/workriver/2/install.sh "$@" 2> /tmp/said || { echo "not refused: $*"; exit 1; }
        grep "its data is not in /home/me/workriver-data.*Nothing is changed" /tmp/said || { cat /tmp/said; exit 1; }
        [ "$(state)" = "$before" ]
    }
    refused
    refused --ssh always-on --join "$1"
    mkdir ~/workriver-data && touch ~/workriver-data/old
    refused
    rm -r ~/workriver-data
    settings=$(cat ~/disk/workriver.json)
    ~/workriver/2/install.sh --data ~/disk > /tmp/said
    tail -n 1 /tmp/said | grep "keeps its version until .serve. and .machine. are both stopped"
    [ "$(readlink ~/workriver/bin) $(cat ~/disk/workriver.json)" = "$(echo ~/workriver/2/linux-*) $settings" ]
    ~/workriver/2/install.sh --data ~/workriver-data > /tmp/said
    [[ $(</tmp/said) != *"keeps its version"* ]]
    settings=$(cat ~/workriver-data/workriver.json)
    ~/workriver/2/install.sh
    [ "$(cat ~/workriver-data/workriver.json)" = "$settings" ]' - "$join" < "$tmp/1.tar.gz" >"$tmp/said" 2>&1 || fail "data elsewhere without systemd: $(cat "$tmp/said")"
ok 'without systemd a run that does not say where the data is begins no other'

# The copy is made of the real directory, whatever its name, when the data is reached through a link.
# A link in the place of the directory itself is refused, as the services refuse it.
docker run --rm -i -u me -e HOME=/home/me --network none "$id" bash -euc '
    mkdir -p ~/workriver "$1" && tar xz -C ~/workriver && ln -s "$1" ~/disk
    first() { ~/workriver/3/linux-*/workriver init --data "$1" --name here && node --no-warnings /srv/first.cjs "$1"; }
    first ~/disk/data
    ! ~/workriver/3/install.sh --data ~/disk/data < /dev/null > /tmp/said
    grep "^  Press Ctrl+C in the windows" /tmp/said
    copy=$(grep "^  .* --stopped && " /tmp/said)
    sh -c "$copy" | tail -n 1 | grep -x "The copy is complete."
    cmp "$1"/data-database-1-*/data/workriver.json ~/disk/data/workriver.json
    ln -s "$1/data" ~/last
    for last in ~/last ~/last/; do
        ! echo yes | ~/workriver/3/install.sh --data $last 2> /tmp/said
        grep "is a link, and workriver takes none" /tmp/said
        grep "Nothing is changed" /tmp/said
    done
    # A database that is a link itself: the copy would hold the link alone, and there is no question.
    for file in workriver.sqlite output.sqlite; do
        mv ~/disk/data/$file ~/elsewhere && ln -s ~/elsewhere ~/disk/data/$file
        ! echo yes | ~/workriver/3/install.sh --data ~/disk/data > /tmp/asked 2> /tmp/said
        grep "$file is a link.*Nothing is changed" /tmp/said
        [[ $(</tmp/asked) != *"Go on?"* ]]
        mv ~/elsewhere ~/disk/data/$file
    done
    # Above the directory, `..` is of what a link leads to, as the services take it, and not of the
    # folder that holds the link, where another workriver may have its data, or nothing is.
    mkdir -p ~/physical/child && ln -s physical/child ~/link
    for data in ~/physical/data ~/data; do
        first $data && echo $data > $data/marker
    done
    for other in there gone; do
        ! ~/workriver/3/install.sh --data ~/link/../data < /dev/null > /tmp/said
        sh -c "$(grep "^  .* --stopped && " /tmp/said)" | tail -n 1 | grep -x "The copy is complete."
        grep -x ~/physical/data ~/physical/data-database-1-*/data/marker
        [ "$(echo ~/data-database-*)" = "$HOME/data-database-*" ]
        rm -r ~/physical/data-database-* && rm -rf ~/data
    done
    echo 3 > ~/says
    ! echo yes | ~/workriver/3/install.sh --data ~/gone 2> /tmp/said
    rm ~/says
    grep "gone cannot be entered. Nothing is changed" /tmp/said
    test ! -e ~/workriver/bin
    echo yes | ~/workriver/3/install.sh --data ~/disk/data > /tmp/said
    [[ $(</tmp/said) != *"keeps its version"* ]]
    ! ~/workriver/3/install.sh --data ~/disk/data < /dev/null > /tmp/said
    grep "installed here already; this change is still to come" /tmp/said' - "/home/me/it's a \$disk" < "$tmp/3.tar.gz" >"$tmp/said" 2>&1 || fail "data behind a link: $(cat "$tmp/said")"
ok 'the copy of data behind a link is of the real directory'
