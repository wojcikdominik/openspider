#!/usr/bin/env bash
# Redirect-Exporte gegen echtes Apache und nginx prüfen (08 AI-084). Die Tests sind im Hauptlauf `ignored`, weil sie die
# Server brauchen; hier laufen sie mit denen des Linux-Runners. Fehlt einer, bricht der Lauf ab, statt still nichts zu prüfen.
set -euo pipefail
PATH="$PATH:/usr/sbin"
missing=()
command -v apache2 > /dev/null || missing+=(apache2)
command -v nginx > /dev/null || missing+=(nginx)
if [ "${#missing[@]}" -gt 0 ]; then
  sudo apt-get update -q
  sudo apt-get install -y -q "${missing[@]}"
fi
apache2 -v | head -n 1
nginx -v

modules=/usr/lib/apache2/modules
export OPENSPIDER_ACCEPT_HTTPD OPENSPIDER_ACCEPT_HTTPD_MODULES="$modules"
OPENSPIDER_ACCEPT_HTTPD="$(command -v apache2)"
export OS_TEST_HTTPD="$OPENSPIDER_ACCEPT_HTTPD" OS_TEST_HTTPD_MODULES="$modules" OS_TEST_NGINX
OS_TEST_NGINX="$(command -v nginx)"

out="$(mktemp)"
cargo test --locked --no-fail-fast -p os-ai --test acceptance_r01_export --test redirects_servers -- \
  --ignored --test-threads=1 | tee "$out"
# Vier Tests der Abnahme und zwei des Pakets; weniger heißt, dass jemand Tests entfernt oder umbenannt hat.
passed="$(grep -c '^test .* ok$' "$out" || true)"
[ "$passed" -ge 6 ] || { echo "Nur $passed von mindestens 6 Tests gelaufen"; exit 1; }
