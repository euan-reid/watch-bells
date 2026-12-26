#!/usr/bin/env bash
set -euo pipefail

export GITHUB_REPOSITORY=example/watch-bells GITHUB_REF_NAME=0.7.2
export MACOS_ARTIFACT=mac.zip WINDOWS_ARTIFACT=windows.exe
export LINUX_X86_64_ARTIFACT=linux-x86_64 LINUX_AARCH64_ARTIFACT=linux-aarch64
fixture="$(mktemp -d)"
trap 'rm -rf "$fixture"' EXIT

# Simulate the paginated REST response without any GitHub credentials.
cat > "$fixture/gh" <<'SH'
#!/usr/bin/env bash
[[ "$1" == api && "$2" == --paginate ]] || exit 2
printf '%s\n' '[{"tag_name":"0.7.1","draft":false,"assets":[]}]' "$PAGE"
exit "${API_STATUS:-0}"
SH
chmod +x "$fixture/gh"
export PATH="$fixture:$PATH"

check() {
  bash .github/scripts/release-state.sh "$@"
}

reject() {
  local expected="$1" message
  shift
  if message="$(check "$@" 2>&1)" || [[ "$message" != *"$expected"* ]]; then
    echo "Expected failure containing '$expected', got '$message'" >&2
    exit 1
  fi
}

export PAGE='[]'
[[ "$(check)" == state=missing ]]
API_STATUS=1 reject "Cannot inspect"
PAGE='[{"tag_name":"0.7.2","draft":false,"assets":[]}]'
reject "push only the new tag"
PAGE='[{"tag_name":"0.7.2","draft":true,"assets":[]}]'
[[ "$(check)" == state=draft ]]
reject "incomplete" draft "$fixture"

files=("$MACOS_ARTIFACT" "$WINDOWS_ARTIFACT" "$LINUX_X86_64_ARTIFACT" "$LINUX_AARCH64_ARTIFACT")
for file in "${files[@]}"; do
  printf 'x' > "$fixture/$file"
done
hash="$(printf 'x' | sha256sum)"
PAGE="$(jq -nc --arg digest "sha256:${hash%% *}" '
  [{tag_name: "0.7.2", draft: true, assets: [
    $ARGS.positional[] | {name: ., size: 1, state: "uploaded", digest: $digest}
  ]}]' --args "${files[@]}")"
[[ "$(check draft "$fixture")" == state=draft ]]
PAGE="$(jq '.[0].draft = false' <<< "$PAGE")"
[[ "$(check published "$fixture")" == state=published ]]
reject "Expected release" draft "$fixture"
printf 'y' > "$fixture/$MACOS_ARTIFACT"
reject "SHA-256" published "$fixture"
PAGE="$(jq '.[0].assets[0].state = "starter"' <<< "$PAGE")"
reject "published without"
