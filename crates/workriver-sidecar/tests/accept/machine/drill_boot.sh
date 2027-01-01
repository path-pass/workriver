#!/bin/bash
# EC2 user data. The driver substitutes the same UTC deadline on all three.
set -euo pipefail
trap 'systemctl poweroff' ERR
deadline=@DEADLINE@
if (( $(date +%s) >= deadline )); then
    systemctl poweroff
    exit 1
fi
when=$(date -u -d "@$deadline" '+%Y-%m-%d %H:%M:%S UTC')
cat >/etc/systemd/system/drill-end.timer <<EOF
[Timer]
OnCalendar=$when
Persistent=true
AccuracySec=1s
Unit=poweroff.target
[Install]
WantedBy=timers.target
EOF
systemctl daemon-reload
systemctl enable --now drill-end.timer
useradd -m -s /bin/bash drill
install -d -m 700 -o drill -g drill /home/drill/.ssh
runuser -u drill -- ssh-keygen -q -t ed25519 -N '' -C drill -f /home/drill/.ssh/id_ed25519
