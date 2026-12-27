# Tailscale, which carries the public address (spec 0042), built from its own release
# (go.mod) with the current Go, for the same reason as deploy/proxy.
FROM golang:1.27-alpine AS build
WORKDIR /src
COPY deploy/tunnel/go.mod deploy/tunnel/go.sum ./
RUN go mod download
RUN mkdir /out && version=$(go list -m -f '{{.Version}}' tailscale.com | tr -d v) \
  && CGO_ENABLED=0 go build -trimpath -o /out/ \
    -ldflags="-s -w -X tailscale.com/version.longStamp=$version -X tailscale.com/version.shortStamp=$version" \
    tailscale.com/cmd/containerboot tailscale.com/cmd/tailscale tailscale.com/cmd/tailscaled

FROM tailscale/tailscale:stable
# As in postgres.Dockerfile.
ARG PATCHED
RUN apk upgrade --no-cache
COPY --from=build /out/ /usr/local/bin/
