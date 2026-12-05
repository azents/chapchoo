# The supplied backend image owns the actual Connector and attachment helper.
# This fixture adds only a deterministic App Server and its Node runtime.
ARG BACKEND_IMAGE
FROM node:24.22.1-bookworm-slim@sha256:be8204d4bd327363357f532187b752ff62759c31bedf98e9e18fc08c9cbd605c AS node-runtime
FROM ${BACKEND_IMAGE}
COPY --from=node-runtime /usr/local/bin/node /usr/local/bin/node
COPY --chmod=0555 codex-app-server.cjs /opt/chapchoo/codex-fixture
