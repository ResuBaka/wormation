#!/usr/bin/env bash
set -euo pipefail

publish() {
  local image=$1 output digest remote
  output=$(docker push "$image")
  digest=$(sed -nE 's/^.*digest: (sha256:[0-9a-f]{64}).*/\1/p' <<< "$output")
  remote=$(docker buildx imagetools inspect --format '{{.Manifest.Digest}}' "$image")
  if [[ -z "$digest" || "$remote" != "$digest" ]]; then
    echo "Digest mismatch for $image: pushed $digest, registry returned $remote" >&2
    return 1
  fi
  echo "Published $image ($digest)"
}

pids=()
images=()
for component in server worker admin-ui; do
  image="${IMAGE_PREFIX:?}-${component}:${IMAGE_TAG:?}"
  images+=("$image")
  publish "$image" &
  pids+=("$!")
done

status=0
for i in "${!pids[@]}"; do
  if ! wait "${pids[$i]}"; then
    echo "Failed to publish or verify ${images[$i]}" >&2
    status=1
  fi
done
exit "$status"
