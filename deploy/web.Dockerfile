# The SvelteKit site (adapter-node). Build context: repository root.
#   docker build -f deploy/web.Dockerfile .
# The build compiles crates/kernels-wasm (the CPU fallback) and crates/experiments, so it needs Rust and Node.

FROM rust:1.95-slim AS build
COPY --from=node:24-slim /usr/local/ /usr/local/
RUN npm install --global pnpm@10.33.2
WORKDIR /src
# The toolchain rust-toolchain.toml pins, in its own layer so code changes reuse it.
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
WORKDIR /src/web
RUN --mount=type=cache,target=/root/.local/share/pnpm/store \
    pnpm install --frozen-lockfile
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    pnpm build
# Runtime needs only production dependencies; `prepare` (svelte-kit sync) is a dev tool.
RUN --mount=type=cache,target=/root/.local/share/pnpm/store \
    rm -rf node_modules && pnpm install --frozen-lockfile --prod --ignore-scripts

FROM node:24-slim
# The site runs with node alone; the package managers only bring holes of their own.
RUN rm -rf /usr/local/lib/node_modules /usr/local/bin/npm /usr/local/bin/npx \
  /usr/local/bin/corepack /usr/local/bin/yarn* /opt/yarn*
WORKDIR /app
COPY --from=build /src/web/package.json ./
COPY --from=build /src/web/node_modules ./node_modules
COPY --from=build /src/web/build ./build
COPY --from=build /src/web/build-en ./build-en
COPY --from=build /src/web/tls-server.js /src/web/languages.js ./
USER node
# Behind the Caddy proxy in compose.server.yaml, over HTTPS with the certificate that
# compose.server.yaml's `tls-init` issues (spec 0023).
ENV NODE_ENV=production HOST=0.0.0.0 PORT=3000 \
    PROTOCOL_HEADER=x-forwarded-proto HOST_HEADER=x-forwarded-host \
    TLS_CERT=/tls/web.crt TLS_KEY=/tls/web.key
EXPOSE 3000
CMD ["node", "tls-server.js"]
