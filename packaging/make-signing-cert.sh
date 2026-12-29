#!/usr/bin/env bash
# Makes the certificate every version for macOS and Windows is signed with, once: macOS binds Input Monitoring to
# it. A new one would take the permission from everybody, so this refuses to make a second.
# Keeps the key in ~/gearapp-signing, where packaging/windows/sign-windows.ps1 reads it (back it up), sets the
# secrets of GitHub, and writes the fingerprint, which is public, to signing-cert.sha1.
# Usage: make-signing-cert.sh [folder]
set -euo pipefail
TO="${1:-$HOME/gearapp-signing}"
HERE="$(cd "$(dirname "$0")" && pwd)"
PRINT="$HERE/signing-cert.sha1"
[ ! -e "$PRINT" ] || { echo "there is a certificate already: $PRINT" >&2; exit 1; }
[ ! -e "$TO/gearapp.p12" ] || { echo "$TO/gearapp.p12 exists" >&2; exit 1; }
umask 077
mkdir -p "$TO"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
printf '%s\n' '[ req ]' 'distinguished_name = dn' 'x509_extensions = ext' 'prompt = no' \
  '[ dn ]' 'CN = Dino VN' 'O = GearApp' \
  '[ ext ]' 'basicConstraints = critical, CA:FALSE' 'keyUsage = critical, digitalSignature' \
  'extendedKeyUsage = critical, codeSigning' 'subjectKeyIdentifier = hash' >"$WORK/cert.cfg"
openssl req -x509 -newkey rsa:2048 -nodes -keyout "$WORK/key.pem" -out "$WORK/cert.pem" -days 9125 -config "$WORK/cert.cfg" 2>/dev/null
P12_PASSWORD="$(openssl rand -hex 24 | tr -d "\r\n")"
export P12_PASSWORD
printf %s "$P12_PASSWORD" >"$TO/password.txt"
# -legacy: the keychain of macOS does not read the newer encryption.
openssl pkcs12 -export -legacy -name "Dino VN" -inkey "$WORK/key.pem" -in "$WORK/cert.pem" \
  -out "$TO/gearapp.p12" -passout env:P12_PASSWORD
base64 -w0 "$TO/gearapp.p12" | gh secret set GEARAPP_SIGN_P12_BASE64
gh secret set GEARAPP_SIGN_P12_PASSWORD <"$TO/password.txt"
openssl x509 -in "$WORK/cert.pem" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g' | tr -d '\r' >"$PRINT"
echo "made $(cat "$PRINT"); keep a copy of $TO"
