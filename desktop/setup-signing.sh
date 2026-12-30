#!/bin/bash
# One-time local development identity. No trust settings or Apple accounts are changed.
set -euo pipefail
umask 077
export PATH=/usr/bin:/bin
dir="$HOME/Library/Application Support/Zakaz SPB Signing"
keychain="$HOME/Library/Keychains/login.keychain-db"
name="Zakaz SPB Local Code Signing"
mkdir -p "$dir"
[[ -f "$keychain" && ! -L "$dir" ]] || exit 1
if [[ -s "$dir/identity" ]]; then
  echo "Локальная подпись уже настроена."
  exit 0
fi
if security find-certificate -c "$name" "$keychain" >/dev/null 2>&1; then
  echo "Сертификат уже существует. Восстановите его отпечаток в $dir/identity." >&2
  exit 1
fi
tmp=$(mktemp -d)
cleanup() {
  for file in "$tmp"/{pair.pem,cert.pem,req.cnf}; do
    if [[ -f "$file" ]]; then unlink "$file"; fi
  done
  rmdir "$tmp"
}
trap cleanup EXIT
cat > "$tmp/req.cnf" <<EOF
[req]
distinguished_name = dn
prompt = no
x509_extensions = code
[dn]
CN = $name
[code]
basicConstraints = critical,CA:FALSE
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
subjectKeyIdentifier = hash
EOF
openssl req -new -x509 -newkey rsa:3072 -sha256 -days 3650 -nodes \
  -config "$tmp/req.cnf" -out "$tmp/cert.pem" -keyout "$tmp/pair.pem"
cat "$tmp/cert.pem" >> "$tmp/pair.pem"
# codesign accepts a SHA-1 fingerprint to identify a certificate, not to sign the app.
identity=$(openssl x509 -in "$tmp/cert.pem" -noout -sha1 -fingerprint | cut -d= -f2 | tr -d :)
[[ "$identity" =~ ^[A-F0-9]{40}$ ]]
security import "$tmp/pair.pem" -k "$keychain" -f pemseq -x -T /usr/bin/codesign
printf '%s\n' "$identity" > "$dir/identity"
echo "Подпись Zakaz SPB настроена для этого Mac."
