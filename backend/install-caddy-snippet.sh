#!/bin/sh
# Run as root on the Oracle server: add the account backend block to the Caddyfile once.
set -e
if ! grep -q 'hexium-auth.132.145.26.29.sslip.io' /etc/caddy/Caddyfile; then
    cat /home/ubuntu/hexium-auth/Caddyfile.snippet >> /etc/caddy/Caddyfile
fi
