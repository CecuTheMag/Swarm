# The public image with the fixes its packages got since it was built (spec 0056).
FROM postgres:18-alpine
# `just deploy` passes the date, so a day's fixes are not hidden by the build's cache.
ARG PATCHED
RUN apk upgrade --no-cache
