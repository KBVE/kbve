# base-builder plus headless Chromium and its libraries, for browser tests.
FROM ghcr.io/kbve/kbve/base-builder:0.2.8

# The version pnpm-lock.yaml gives @playwright/test. On another, a job's
# `playwright install` downloads its own browser over this one.
ARG PLAYWRIGHT_VERSION=1.66.1
# Not the default path: the runner mounts an empty volume there.
ENV PLAYWRIGHT_BROWSERS_PATH=/ms-playwright
RUN npx -y "playwright@${PLAYWRIGHT_VERSION}" install --with-deps --only-shell chromium && \
    rm -rf /var/lib/apt/lists/* /root/.npm
