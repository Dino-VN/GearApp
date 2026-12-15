#!/usr/bin/env bash
# Creates a stable self-signed macOS Code Signing certificate ("GearApp Self-Signed")
# in the target keychain (default: login.keychain-db) so macOS TCC (Input Monitoring)
# and Notification Center recognize GearApp as one consistent app across updates.
#
# Usage:
#   setup-self-signed-cert.sh [cert_name] [keychain_path] [keychain_password]
set -euo pipefail

CERT_NAME="${1:-GearApp Self-Signed}"
KEYCHAIN="${2:-$HOME/Library/Keychains/login.keychain-db}"
KEYCHAIN_PASSWORD="${3:-}"

if [ -n "$KEYCHAIN_PASSWORD" ]; then
  if [ ! -f "$KEYCHAIN" ]; then
    security create-keychain -p "$KEYCHAIN_PASSWORD" "$KEYCHAIN"
  fi
  security set-keychain-settings -lut 21600 "$KEYCHAIN"
  security unlock-keychain -p "$KEYCHAIN_PASSWORD" "$KEYCHAIN"
  security list-keychains -d user -s "$KEYCHAIN" login.keychain-db
fi

if security find-identity -p codesigning "$KEYCHAIN" 2>/dev/null | grep -q "\"$CERT_NAME\""; then
  echo "Certificate '$CERT_NAME' already exists in $KEYCHAIN."
  exit 0
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

cat > "$TMP/cert.cfg" <<EOF
[ req ]
default_bits       = 2048
distinguished_name = req_dn
x509_extensions    = codesign_ext
prompt             = no

[ req_dn ]
CN = ${CERT_NAME}
O  = GearApp

[ codesign_ext ]
basicConstraints       = critical, CA:FALSE
keyUsage               = critical, digitalSignature
extendedKeyUsage       = critical, codeSigning
subjectKeyIdentifier   = hash
EOF

openssl req -x509 -newkey rsa:2048 -nodes \
  -keyout "$TMP/key.pem" -out "$TMP/cert.pem" \
  -days 3650 -config "$TMP/cert.cfg" 2>/dev/null

openssl pkcs12 -export -legacy \
  -inkey "$TMP/key.pem" -in "$TMP/cert.pem" \
  -out "$TMP/cert.p12" -passout pass:gearapp-local 2>/dev/null

security import "$TMP/cert.p12" -k "$KEYCHAIN" -P "gearapp-local" -T /usr/bin/codesign -A >/dev/null
if [ -n "$KEYCHAIN_PASSWORD" ]; then
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$KEYCHAIN_PASSWORD" "$KEYCHAIN" >/dev/null
fi
echo "Installed '$CERT_NAME' into $KEYCHAIN."
security find-identity -p codesigning "$KEYCHAIN"
