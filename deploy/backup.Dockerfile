# PostgreSQL's tools and age, for the nightly dumps encrypted to the owner's key
# (deploy/backup, spec 0023).
FROM postgres:18-alpine
RUN apk add --no-cache age
