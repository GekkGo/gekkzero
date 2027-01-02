#!/usr/bin/env bash
# Run against an already loaded image.
set -euo pipefail

image=${1:?image reference required}
platform=${2:?platform required}
version=${3:?version required}
revision=${4:?source commit required}
scratch=$(mktemp -d "${TMPDIR:-/tmp}/gekkzero-smoke.XXXXXX")
trap 'rm -rf "$scratch"' EXIT

# The image must be able to write a synthetic trace as its default, non-root user.
chmod 0777 "$scratch"

test "$(docker image inspect --format '{{.Os}}/{{.Architecture}}' "$image")" = "$platform"
test "$(docker image inspect --format '{{.Config.User}}' "$image")" = "65532:65532"
test "$(docker image inspect --format '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$image")" = "$revision"
test "$(docker image inspect --format '{{index .Config.Labels "org.opencontainers.image.version"}}' "$image")" = "$version"

run=(docker run --rm --platform "$platform" --network none --read-only --cap-drop ALL --security-opt no-new-privileges)
test "$("${run[@]}" "$image" --version)" = "gekkzero $version"
"${run[@]}" "$image" > "$scratch/help"
grep -F 'replay FILE' "$scratch/help"
"${run[@]}" "$image" bench --verify-determinism > "$scratch/bench"
grep -F 'Bit-exact replay determinism: PASS' "$scratch/bench"
"${run[@]}" --mount "type=bind,src=$scratch,dst=/data" "$image" record-mcap --out /data/tunnel.mcap
test -s "$scratch/tunnel.mcap"
"${run[@]}" --mount "type=bind,src=$scratch,dst=/data,readonly" "$image" replay /data/tunnel.mcap > "$scratch/replay"
grep -F 'HPL_max_m' "$scratch/replay"
grep -F 'Nominal' "$scratch/replay"
