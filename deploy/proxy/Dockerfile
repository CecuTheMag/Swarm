# Caddy, built from its own release (go.mod) with the current Go: the public image is
# rebuilt only when Caddy has a release, and holes in Go's HTTP code reach it (spec 0056).
FROM golang:1.27-alpine AS build
WORKDIR /src
COPY deploy/proxy/go.mod deploy/proxy/go.sum ./
RUN go mod download
RUN version=$(go list -m -f '{{.Version}}' github.com/caddyserver/caddy/v2) \
  && CGO_ENABLED=0 go build -trimpath -o /caddy \
    -ldflags="-s -w -X github.com/caddyserver/caddy/v2.CustomVersion=$version" \
    github.com/caddyserver/caddy/v2/cmd/caddy

FROM caddy:2-alpine
# As in postgres.Dockerfile.
ARG PATCHED
RUN apk upgrade --no-cache
COPY --from=build /caddy /usr/bin/caddy
