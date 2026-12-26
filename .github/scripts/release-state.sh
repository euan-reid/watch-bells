#!/usr/bin/env bash
# Inspect before building and again with write access before publishing.
# With a state and directory, also verify the uploaded bytes against that copy.
set -euo pipefail

tag=${GITHUB_REF_NAME:?}
files=("$MACOS_ARTIFACT" "$WINDOWS_ARTIFACT" "$LINUX_X86_64_ARTIFACT" "$LINUX_AARCH64_ARTIFACT")
fail() {
  echo "::error::$*" >&2
  exit 1
}

# The releases list includes drafts for callers with push access. A failed
# lookup must never be mistaken for permission to create a new release.
if ! release="$(
  gh api --paginate "repos/$GITHUB_REPOSITORY/releases?per_page=100" |
    jq -cse --arg tag "$tag" '
      if length == 0 or any(.[]; type != "array") then error("invalid release list") else . end
      | [.[][] | select(.tag_name == $tag)]
      | if length == 0 then {state: "missing"}
        elif length > 1 then error("multiple releases for the same tag")
        elif .[0].draft == true then .[0] + {state: "draft"}
        elif .[0].draft == false then .[0] + {state: "published"}
        else error("unknown release state") end
    '
)"; then
  fail "Cannot inspect GitHub releases for $tag. Check API access and retry."
fi

state="$(jq -er .state <<< "$release")"
if [[ "$state" == published || $# -gt 0 ]]; then
  expected="$(jq -nc '$ARGS.positional | sort' --args "${files[@]}")"
  if ! jq -e --argjson expected "$expected" '
    (.assets | map(.name) | sort) == $expected and
    all(.assets[]; .state == "uploaded" and .size > 0)
  ' <<< "$release" >/dev/null; then
    echo "Expected $expected" >&2
    jq -c '[.assets[]? | {name, state, size}]' <<< "$release" >&2
    if [[ "$state" == published ]]; then
      fail "Release $tag was published without the four expected binaries. Immutable releases cannot be repaired. Bump the patch version and push only the new tag. Let Actions publish the release."
    fi
    fail "Release $tag has an incomplete upload. Leave it unpublished and rerun the workflow after correcting the draft."
  fi
fi

if [[ $# -gt 0 ]]; then
  [[ "$state" == "$1" ]] || fail "Expected release $tag to be $1, found $state."
  for file in "${files[@]}"; do
    digest="$(sha256sum "$2/$file")"
    jq -e --arg name "$file" --arg digest "sha256:${digest%% *}" \
      'any(.assets[]; .name == $name and .digest == $digest)' <<< "$release" >/dev/null ||
      fail "GitHub's SHA-256 digest for $file does not match $2. Check the $state release before continuing."
  done
fi

echo "state=$state"
