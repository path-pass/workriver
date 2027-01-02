# A machine of the installer's test (run.sh beside it): a server's Ubuntu with systemd, polkit,
# sshd and git, and one account, `me`, that no sudo helps. The release of the runner that builds the
# program (.github/workflows/suite.yml, `product`): change them together. The digest is the index
# of all architectures: docker buildx imagetools inspect ubuntu:VERSION
FROM ubuntu:26.04@sha256:a8417def3fc37c2d8cf513fe69ef871d415a45a27847779fae461c5047710edd
RUN apt-get update && \
    apt-get install -y --no-install-recommends \
      curl dbus-user-session git jq libpam-systemd nodejs openssh-server polkitd procps systemd-sysv && \
    rm -rf /var/lib/apt/lists/*
# Both machines are this image, so each lets `me` of the other in and knows its host key. The keys
# are made here, for these containers alone. `by-agent` is the way there with an ssh-agent's key only.
RUN useradd -m -s /bin/bash me && install -d -m 700 -o me -g me /home/me/.ssh && cd /home/me/.ssh && \
    ssh-keygen -q -t ed25519 -N '' -f id_ed25519 && cp id_ed25519.pub authorized_keys && \
    echo "hub,work $(cat /etc/ssh/ssh_host_ed25519_key.pub)" > known_hosts && \
    printf 'Host always-on by-agent\n  HostName hub\nHost by-agent\n  IdentityFile none\n' > config && chown me:me *
# The one stand-in: the product's own test harness, where a login finds it as `claude`. It notes a
# TERM in `termed`.
COPY claude.cjs /home/me/.local/bin/
RUN cd /home/me/.local/bin && chown -R me:me /home/me/.local && \
    echo 'process.on("SIGTERM", () => { fs.writeFileSync(`${__dirname}/termed`, ""); process.exit() })' >> claude.cjs && \
    printf '#!/bin/sh\n[ "$1" = --version ] && exec echo "2.1.340 (Claude Code)"\nexec node "$0.cjs" "$@"\n' > claude && chmod 755 claude
# What puts a machine's data back to the first version of the databases.
COPY first.cjs main-schema-1.sql output-schema-1.sql /srv/
STOPSIGNAL SIGRTMIN+3
CMD ["/sbin/init"]
