# docker/browser

`ghcr.io/kbve/kbve/base-browser`: `base-builder` with the
headless Chromium of one Playwright release and the libraries it links, for the
jobs that build a site and then test it in a browser.

`PLAYWRIGHT_VERSION` follows `@playwright/test` in `pnpm-lock.yaml`. A job still
runs `playwright install --only-shell chromium`, which does nothing when the two
agree and downloads the right browser when they do not.

Any change to the image needs a bump of `version.toml`, which publishes it.
