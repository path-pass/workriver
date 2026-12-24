# The system the page's tests run in, for the CI's e2e job and for a run on a developer's machine
# alike: image.sh beside it builds it. Playwright's own image, with its browsers and what they
# need. A new Playwright is three changes together: frontend/web/pnpm-lock.yaml, the tag below and
# its digest, which is the index of all architectures and not one of them:
#   docker buildx imagetools inspect mcr.microsoft.com/playwright:vVERSION-resolute
FROM mcr.microsoft.com/playwright:v1.65.2-resolute@sha256:c424a656aef80684464f8cf7d7b44317454ebe9899aeb231fc887767fcb28fab
ARG PLAYWRIGHT
# The digest decides what is pulled and the tag is only read by people: ask the image itself.
RUN has=$(sed -nE 's/.*"driverVersion": "([^"]+)".*/\1/p' /ms-playwright/.docker-info) && \
    { [ -n "$PLAYWRIGHT" ] && [ "$has" = "$PLAYWRIGHT" ] || { echo "the image has Playwright '$has', pnpm-lock.yaml '$PLAYWRIGHT': change the digest" >&2; exit 1; }; }
ARG NODE
# Fonts: GitHub's Ubuntu 26.04 runner has these four and Playwright's image has not. With them
# sans-serif is DejaVu Sans, a wide face: a text that only just fits elsewhere is cut here.
# The rest is what the specs, the product-path case and the daemon run.
RUN apt-get update && \
    apt-get install -y --no-install-recommends \
      fonts-dejavu-core fonts-dejavu-extra fonts-dejavu-mono fonts-lato \
      git perl procps python3 sqlite3 && \
    rm -rf /var/lib/apt/lists/*
RUN npm install --prefix /opt/node --no-audit --no-fund "node@$NODE" && npm cache clean --force
ENV PATH=/opt/node/node_modules/.bin:$PATH
USER pwuser
RUN node -v && git --no-lazy-fetch --version && fc-match sans-serif | grep -F 'DejaVu Sans'
