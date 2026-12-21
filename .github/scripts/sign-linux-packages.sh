#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Clanto Services srls <info@clanto.it>
# SPDX-License-Identifier: AGPL-3.0-only OR Apache-2.0
#
# Firma <pacchetto>.sig per l'aggiornamento Linux dal servizio (src/clanto/release_sig.rs):
# Ed25519 in base64 di "clanto-release-v1\n<nome file>\n<SHA-256 binario del file>".
# CLANTO_RELEASE_SIGNING_KEY: chiave privata PEM. CLANTO_RELEASE_KEY: pubblica fissata al build.
# Senza chiave pubblica al build i client non verificano e non si firma; con la pubblica ma senza
# la privata, o con le due che non corrispondono, il build si ferma: gli aggiornamenti fallirebbero.
set -euo pipefail

if [[ -z "${CLANTO_RELEASE_KEY:-}" ]]; then
  echo "CLANTO_RELEASE_KEY non impostata: pacchetti non firmati"
  exit 0
fi
if [[ -z "${CLANTO_RELEASE_SIGNING_KEY:-}" ]]; then
  echo "::error::CLANTO_RELEASE_KEY impostata ma manca CLANTO_RELEASE_SIGNING_KEY"
  exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
chmod 700 "$work"
printf '%s\n' "$CLANTO_RELEASE_SIGNING_KEY" > "$work/key.pem"

pub=$(openssl pkey -in "$work/key.pem" -pubout -outform DER | tail -c 32 | base64 -w0)
if [[ "$pub" != "$CLANTO_RELEASE_KEY" ]]; then
  echo "::error::CLANTO_RELEASE_SIGNING_KEY non corrisponde a CLANTO_RELEASE_KEY"
  exit 1
fi

for file in "$@"; do
  name=$(basename "$file")
  { printf 'clanto-release-v1\n%s\n' "$name"; openssl dgst -sha256 -binary "$file"; } > "$work/msg"
  openssl pkeyutl -sign -inkey "$work/key.pem" -rawin -in "$work/msg" | base64 -w0 > "$file.sig"
  openssl pkeyutl -verify -pubin -inkey <(openssl pkey -in "$work/key.pem" -pubout) \
    -rawin -in "$work/msg" -sigfile <(base64 -d "$file.sig") > /dev/null
  echo "firmato $name"
done
