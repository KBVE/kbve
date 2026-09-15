# The browser client, served from mmorpg.kbve.com.
#
# No build stage. The bundle is built once by ci-web-game.yml -- compiled,
# smoked in a real browser, and pushed to itch -- and handed here as a named
# build context so the image is the artefact that was tested rather than a
# second compile of the same source that might not be.
#
#   docker buildx build --build-context dist=<path to dist> apps/arcade/kbve-mmorpg/web
#
# So this directory's own context is these two files, and nothing here needs the
# repository.

FROM nginx:1.29-alpine

COPY nginx.conf /etc/nginx/nginx.conf
COPY --from=dist / /usr/share/nginx/html

# Precompressed beside each original, for `gzip_static`. Done once at build time
# because every player fetches the same bytes: the wasm is several megabytes and
# compressing it per request is work repeated for an answer that never changes.
#
# Only where it pays. A file that comes out larger compressed -- already-packed
# KTX2 textures, the odd tiny file whose gzip header outweighs it -- has its .gz
# thrown away, so `gzip_static` falls through to the original rather than
# serving a bigger one. Media that is already compressed is skipped outright.
RUN find /usr/share/nginx/html \
        -type f \
        ! -name '*.gz' \
        ! -name '*.ktx2' \
        ! -name '*.png' \
        ! -name '*.jpg' \
        ! -name '*.jpeg' \
        ! -name '*.webp' \
        ! -name '*.ogg' \
        ! -name '*.mp3' \
        -print0 \
    | xargs -0 -r -n1 gzip -9 -k \
    && find /usr/share/nginx/html -type f -name '*.gz' -print0 \
    | while IFS= read -r -d '' packed; do \
        original="${packed%.gz}"; \
        if [ ! -f "$original" ] || [ "$(stat -c %s "$packed")" -ge "$(stat -c %s "$original")" ]; then \
            rm -f "$packed"; \
        fi; \
    done

# Matches the containerPort the deployment's probes and Service both name.
EXPOSE 5403

# nginx's own image already runs it in the foreground under this entrypoint; it
# is named here so a reader does not have to know that to know what runs.
CMD ["nginx", "-g", "daemon off;"]
