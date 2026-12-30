# check=skip=FromPlatformFlagConstDisallowed
# Upstream postgres-meta at a pinned commit, with patches/ applied on top. The
# commit is checked as well as the tag, because a tag can be moved.
#
# Node 22 rather than the workspace's 24: upstream builds and tests on 22
# (.nvmrc), and the patches are proven against that.
FROM --platform=linux/amd64 node:22.23.5 AS build
ARG PG_META_TAG=v0.100.0
ARG PG_META_COMMIT=9a2effd147f2f028fa36553ec2c7eeec80d7f8fc
WORKDIR /usr/src/app
RUN git clone --depth 1 --branch "${PG_META_TAG}" https://github.com/supabase/postgres-meta.git . && \
    test "$(git rev-parse HEAD)" = "${PG_META_COMMIT}"
COPY patches/ /patches/
RUN git apply /patches/*.patch
RUN npm clean-install && npm run build && npm prune --omit=dev

FROM --platform=linux/amd64 node:22.23.5-slim
# npm, corepack and yarn are only for installing; leaving them in ships their
# own advisories in an image that never runs them.
RUN apt-get update && apt-get upgrade -y && \
    apt-get install -y --no-install-recommends ca-certificates && \
    rm -rf /var/lib/apt/lists/* && \
    rm -rf /usr/local/lib/node_modules /usr/local/bin/npm /usr/local/bin/npx /usr/local/bin/corepack \
        /opt/yarn-* /usr/local/bin/yarn /usr/local/bin/yarnpkg
WORKDIR /usr/src/app
COPY --from=build /usr/src/app/node_modules node_modules
COPY --from=build /usr/src/app/dist dist
COPY --from=build /usr/src/app/package.json ./
ENV PG_META_PORT=8080
USER node
EXPOSE 8080
CMD ["node", "dist/server/server.js"]
