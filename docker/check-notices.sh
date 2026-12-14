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
id=$(docker run -d -p 127.0.0.1::80 -e WORMATION_API_UPSTREAM=127.0.0.1:8080 "$image")
trap 'docker rm -f "$id" >/dev/null' EXIT
url="http://$(docker port "$id" 80/tcp)/licenses"
curl --retry 5 --retry-connrefused -fsS "$url" | grep -i '<!doctype html>'
for file in THIRD_PARTY_LICENSES.txt third-party-licenses.json; do
  docker exec "$id" cat "/usr/share/nginx/html/licenses/$file" | cmp "$dir/$file" -
  curl -fsS "$url/$file" | cmp "$dir/$file" -
done
test "$(curl -sS -o /dev/null -w '%{http_code}' "$url/missing.txt")" = 404
node --test scripts/licenses/model.test.mjs
