"""Private management access for the three-machine case. See accept-ec2.md 11."""
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import drill


def run(*cmd, stdin=None):
    return subprocess.check_output(cmd, input=stdin, text=True).strip()


def containers():
    # Use the installer's systemd base, before its account and shared fixture keys.
    image = "wr-trio-" + secrets.token_hex(5)
    (work / "docker").write_text(image)
    base = (Path(__file__).resolve().parents[5] / "packaging/test/Dockerfile").read_text().split("# Both machines")[0]
    run("docker", "build", "-q", "-t", image, "-", stdin=base.replace("curl dbus", "socat iptables curl dbus") +
        "STOPSIGNAL SIGRTMIN+3\nCMD [\"/sbin/init\"]\n")
    run("docker", "network", "create", "--internal", image)
    peers = {}
    for host in "ABC":
        name = image + host
        run("docker", "run", "-d", "--name", name, "--network", image, "--hostname", host,
            "--privileged", "--cgroupns=private", "--tmpfs", "/run", "--tmpfs", "/tmp:exec", image)
        peer = peers[host] = {"address": run("docker", "inspect", "-f",
            "{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}", name)}
        setup = Path(drill.__file__).with_name("drill_boot.sh").read_text().split("useradd", 1)[1]
        peer["keys"] = run("docker", "exec", name, "bash", "-ec",
            "systemctl is-system-running --wait || true\n"
            "ssh-keygen -q -t ed25519 -N '' -f /etc/ssh/trio\n"
            "echo 'HostKey /etc/ssh/trio' > /etc/ssh/sshd_config.d/trio.conf\n"
            "systemctl restart ssh\nuseradd" + setup +
            "cut -d ' ' -f1,2 /etc/ssh/trio.pub /home/drill/.ssh/id_ed25519.pub").splitlines()[-2:]
    drill.save(work / "peers.json", peers)
    for host in peers:
        admin(host, drill.install(peers, host))


def admin(host, script, until=None):
    if local:
        return run("docker", "exec", (work / "docker").read_text() + host, "bash", "-ec", script)
    return drill.send(data["resources"][host], "set -e\n" + script, until or time.monotonic() + 300).strip()


def connect():
    if not local:
        run(sys.executable, "-I", "-B", drill.__file__, work, "check")
    peers = json.loads((work / "peers.json").read_text()) if local else data["peers"]
    key = work / "controller"
    if not key.exists():
        run("ssh-keygen", "-q", "-t", "ed25519", "-C", "controller", "-N", "", "-f", key)
    public = key.with_suffix(".pub").read_text().strip()
    with (work / "config").open("w") as config, (work / "known").open("w") as known:
        for host, peer in peers.items():
            if local:
                proxy = f"docker exec -i {(work / 'docker').read_text()}{host} socat - TCP:127.0.0.1:22"
            else:
                proxy = ("aws ssm start-session --region us-east-1 --document-name AWS-StartSSHSession "
                         f"--target {data['resources'][host]} --parameters portNumber=22")
                admin(host, "dnf -y install git nodejs24 iptables-nft procps-ng >/dev/null\n"
                      "node --version || ln -sf /usr/bin/node-24 /usr/local/bin/node\n"
                      "node --version\nloginctl enable-linger drill")
            admin(host, f"cd /home/drill/.ssh; grep -Fxq '{public}' authorized_keys || echo '{public}' >>authorized_keys")
            print(host, peer["keys"][0], file=known)
            print(f"Host {host}\n  ProxyCommand {proxy}", file=config)
        print(f"""Host *
  User drill
  IdentityFile "{key}"
  UserKnownHostsFile "{work / 'known'}"
  GlobalKnownHostsFile /dev/null
  IdentityAgent none
  IdentitiesOnly yes
  StrictHostKeyChecking yes
  BatchMode yes
  ConnectTimeout 15
  LogLevel ERROR""", file=config)


if __name__ == "__main__":
    os.umask(0o077)
    work = Path(sys.argv[1]).resolve()
    action = sys.argv[2]
    local = action == "containers" or (work / "docker").exists()
    if not local:
        data = json.loads((work / "manifest.json").read_text())
    if action == "containers":
        work.mkdir()
        containers()
        connect()
    elif action == "connect":
        connect()
    elif action == "down" and local:
        image = (work / "docker").read_text()
        if not re.fullmatch(r"wr-trio-[0-9a-f]{10}", image):
            sys.exit("not a drill container name")
        run("docker", "rm", "-f", *(image + h for h in "ABC"))
        run("docker", "network", "rm", image)
        run("docker", "rmi", image)
    elif action in ("drop", "restore"):
        peers = json.loads((work / "peers.json").read_text()) if local else data["peers"]
        rule = f"OUTPUT -p tcp -d {peers['A']['address']} --dport 22 -j DROP"
        if action == "drop":
            admin("B", f"iptables -C {rule} 2>/dev/null || iptables -I {rule}")
        else:
            print(admin("B", f"if iptables -C {rule}; then iptables -D {rule}; date +%s%3N; "
                             "else test $? = 1; fi"), end="")
    elif action in ("linger", "booted"):
        for host in ("A" if action == "booted" else "ABC"):
            units = "workriver-machine" + (" workriver-data" if host == "A" else "")
            admin(host, f"""systemctl is-system-running --wait >/dev/null || true
test "$(loginctl show-user drill -p Linger)" = Linger=yes
# The controller comes through loopback. B and C's product forwards stay up.
for s in $(loginctl show-user drill --value -p Sessions); do
  case $(loginctl show-session "$s" --value -p RemoteHost) in 127.*|::1|localhost) exit 1;; esac
done
for u in {units}; do
  systemctl --user -M drill@.host is-active --quiet "$u"
done""")
    elif action == "reboot":
        if local:
            run("docker", "restart", (work / "docker").read_text() + "A")
        else:
            until = time.monotonic() + 300
            boot = "cat /proc/sys/kernel/random/boot_id"
            old = admin("A", boot, until)
            if not old:
                sys.exit("missing boot_id on A")
            admin("A", "systemd-run --on-active=20s --timer-property=AccuracySec=1s systemctl reboot", until)
            time.sleep(25)  # Avoid sending an SSM command during shutdown.
            while not (current := admin("A", boot, until)) or current == old:
                drill.pause(until)
            sys.exit(subprocess.call([sys.executable, "-I", "-B", drill.__file__, work, "check"]))
    else:
        sys.exit("expected containers, connect, down, drop, restore, linger, booted or reboot")
