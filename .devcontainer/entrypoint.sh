#!/bin/bash
# Runs as root at every container start. Any failure stops the container from starting.
set -eu

# Named volumes start out root-owned.
for p in "$CLAUDE_CONFIG_DIR"; do
  [ -e "$p" ] && chown -R "$DEVCONTAINER_USER:" "$p"
done

exec /usr/local/share/egress-firewall/entrypoint.sh "$@"
