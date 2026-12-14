#!/usr/bin/env bash
set -euo pipefail
dir=admin-ui/public/licenses
prefix=${IMAGE_PREFIX:-wormation}
tag=${IMAGE_TAG:-ci}
for component in server worker admin-ui; do
  image="$prefix-$component:$tag"
  docker run --rm --entrypoint cat "$image" /licenses/LICENSE | cmp LICENSE -
  docker run --rm --entrypoint cat "$image" /licenses/THIRD_PARTY_LICENSES.txt | cmp "$dir/THIRD_PARTY_LICENSES.txt" -
done
page=$(mktemp)
trap 'rm -f "$page"; if [[ -n ${id:-} ]]; then docker rm -f "$id" >/dev/null; fi' EXIT
id=$(docker run -d -p 127.0.0.1::80 -e WORMATION_API_UPSTREAM=127.0.0.1:8080 "$image")
url="http://$(docker port "$id" 80/tcp)/licenses"
# Docker can reset connections while nginx is still rendering its config.
# Keep partial responses from failed attempts out of the HTML assertion.
if ! curl --retry 5 --retry-all-errors --retry-delay 1 --max-time 3 -fsS -o "$page" "$url"; then
  docker logs "$id" >&2
  exit 1
fi
grep -i '<!doctype html>' "$page"
for file in THIRD_PARTY_LICENSES.txt third-party-licenses.json; do
  docker exec "$id" cat "/usr/share/nginx/html/licenses/$file" | cmp "$dir/$file" -
  curl -fsS "$url/$file" | cmp "$dir/$file" -
done
test "$(curl -sS -o /dev/null -w '%{http_code}' "$url/missing.txt")" = 404
node --test scripts/licenses/model.test.mjs
