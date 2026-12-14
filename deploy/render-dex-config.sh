#!/bin/sh
set -eu

require_env() {
  name="$1"
  eval "value=\${$name:-}"
  if [ -z "$value" ]; then
    echo "missing required environment variable: $name" >&2
    exit 1
  fi
}

escape_sed_replacement() {
  printf '%s' "$1" | sed -e 's/[\\&|]/\\&/g'
}

for name in \
  MPEX_DOMAIN \
  DEX_ADMIN_EMAIL \
  DEX_ADMIN_PASSWORD_HASH_B64 \
  DEX_VIEWER_EMAIL \
  DEX_VIEWER_PASSWORD_HASH_B64
do
  require_env "$name"
done

# Bcrypt hashes contain '$', which Docker Compose interpolates in env files.
# Operators therefore supply base64-encoded hashes; no compose escaping is
# needed and the plaintext password never enters this repository or image.
DEX_ADMIN_PASSWORD_HASH=$(printf '%s' "$DEX_ADMIN_PASSWORD_HASH_B64" | base64 -d)
DEX_VIEWER_PASSWORD_HASH=$(printf '%s' "$DEX_VIEWER_PASSWORD_HASH_B64" | base64 -d)

case "$DEX_ADMIN_PASSWORD_HASH" in
  \$2[aby]\$*) ;;
  *) echo "DEX_ADMIN_PASSWORD_HASH_B64 does not decode to a bcrypt hash" >&2; exit 1 ;;
esac
case "$DEX_VIEWER_PASSWORD_HASH" in
  \$2[aby]\$*) ;;
  *) echo "DEX_VIEWER_PASSWORD_HASH_B64 does not decode to a bcrypt hash" >&2; exit 1 ;;
esac

if [ "$DEX_ADMIN_EMAIL" = "$DEX_VIEWER_EMAIL" ]; then
  echo "DEX_ADMIN_EMAIL and DEX_VIEWER_EMAIL must be distinct" >&2
  exit 1
fi
case "$DEX_ADMIN_EMAIL|$DEX_VIEWER_EMAIL" in
  *@mpex.dev*)
    echo "development @mpex.dev identities are not allowed in production Dex config" >&2
    exit 1
    ;;
esac
if [ "$DEX_ADMIN_PASSWORD_HASH" = "$DEX_VIEWER_PASSWORD_HASH" ]; then
  echo "admin and viewer bcrypt hashes must be distinct" >&2
  exit 1
fi

sed \
  -e "s|__MPEX_DOMAIN__|$(escape_sed_replacement "$MPEX_DOMAIN")|g" \
  -e "s|__DEX_ADMIN_EMAIL__|$(escape_sed_replacement "$DEX_ADMIN_EMAIL")|g" \
  -e "s|__DEX_ADMIN_PASSWORD_HASH__|$(escape_sed_replacement "$DEX_ADMIN_PASSWORD_HASH")|g" \
  -e "s|__DEX_VIEWER_EMAIL__|$(escape_sed_replacement "$DEX_VIEWER_EMAIL")|g" \
  -e "s|__DEX_VIEWER_PASSWORD_HASH__|$(escape_sed_replacement "$DEX_VIEWER_PASSWORD_HASH")|g" \
  /config.prod.template.yaml > /rendered/config.yaml

# The dex image runs as uid/gid 1001. The rendered file contains password
# hashes, so keep it readable only by that service account inside the volume.
chown 1001:1001 /rendered/config.yaml
chmod 600 /rendered/config.yaml

echo "rendered dex production config"
