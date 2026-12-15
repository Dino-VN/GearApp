#!/usr/bin/env bash
# Creates a stable self-signed macOS Code Signing certificate ("GearApp Self-Signed")
# in the current user's login keychain so macOS TCC (Input Monitoring) and
# Notification Center recognize GearApp as one consistent app across updates.
set -euo pipefail

CERT_NAME="${1:-GearApp Self-Signed}"
KEYCHAIN="$HOME/Library/Keychains/login.keychain-db"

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
echo "Installed '$CERT_NAME' into $KEYCHAIN."
security find-identity -p codesigning "$KEYCHAIN"
