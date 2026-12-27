#!/bin/bash
# The steps of the release workflow (.github/workflows/release.yml). docs/MAINTAINING.md says how a
# release goes. `plan`, `pack` and `notes` publish nothing and run on any machine with bash, git, curl, jq,
# cargo, node and npm; `publish` and `github` are for the workflow.
#
#   release.sh plan             the packages whose version is not out yet, as `name version` lines
#   release.sh pack <dir>       packs them into <dir>, compiles the packed crates, writes SHA256;
#                               compiles in RELEASE_TARGET_DIR when that is set, and removes it
#   release.sh notes            the text of the GitHub release, from the changelogs
#   release.sh publish <dir>    publishes them; one that is out with the same bytes is passed over
#   release.sh github <file>    tags the commit and makes the GitHub release
set -euo pipefail
cd "$(dirname "$0")/../.."
REPO=ltdangkhoa/amba-office
# In the order of publishing: each needs the ones before it.
PACKAGES="amba-office amba-office-view amba-office-session amba-office-tauri amba-office-render amba-office-vue"

die() { echo "STOP: $*" >&2; exit 1; }
dir_of() {
  case $1 in
    amba-office) echo . ;;
    amba-office-render) echo render-ts ;;
    amba-office-vue) echo vue ;;
    *) echo "crates/$1" ;;
  esac
}
# The Tauri plugin belongs to the workspace of the studio, so cargo finds it only by its manifest.
which_crate() { if [ "$1" = amba-office-tauri ]; then echo "--manifest-path crates/$1/Cargo.toml"; else echo "-p $1"; fi; }
is_npm() { [ "$1" = amba-office-render ] || [ "$1" = amba-office-vue ]; }
version_of() {
  if is_npm "$1"; then jq -er .version "$(dir_of "$1")/package.json"
  else sed -n 's/^version = "\(.*\)"$/\1/p' "$(dir_of "$1")/Cargo.toml" | head -1; fi
}
file_of() { if is_npm "$1"; then echo "$1-$2.tgz"; else echo "$1-$2.crate"; fi; }

# The checksum the registry has for a version; empty when it is not out. Anything but a clear answer stops.
sum_out() {
  local body code url
  body=$(mktemp)
  if is_npm "$1"; then url=https://registry.npmjs.org/$1/$2; else url=https://index.crates.io/${1:0:2}/${1:2:2}/$1; fi
  code=$(curl -sSL -m 60 --retry 3 -H 'Cache-Control: no-cache' -o "$body" -w '%{http_code}' "$url") || die "no answer for $1"
  case $code in
    200) if is_npm "$1"; then jq -er .dist.integrity "$body"; else jq -r --arg v "$2" 'select(.vers == $v) | .cksum' "$body"; fi ;;
    404) ;;
    *) die "$url: HTTP $code" ;;
  esac
  rm -f "$body"
}
sum_here() {
  if is_npm "$1"; then echo "sha512-$(openssl dgst -sha512 -binary "$2" | openssl base64 -A)"
  else shasum -a 256 "$2" | cut -d' ' -f1; fi
}
# The part of a changelog that is about one version, without its heading.
section() { awk -v h="## [$2]" 'index($0, h) == 1 {on = 1; next} on && (/^## \[/ || /^\[[^]]*\]: /) {exit} on' "$1"; }
changelog_of() {
  if [ -f "$(dir_of "$1")/CHANGELOG.md" ]; then echo "$(dir_of "$1")/CHANGELOG.md"; else die "$1 has no changelog"; fi
}

plan() {
  local p v last found= engine=
  last=$(git describe --tags --abbrev=0 --match 'v[0-9]*' 2>/dev/null) || die "no release tag here: fetch the tags"
  for p in $PACKAGES; do
    v=$(version_of "$p"); [ -n "$v" ] || die "no version of $p"
    if [ -z "$(sum_out "$p" "$v")" ]; then
      case $p in amba-office | amba-office-session) engine=1 ;; esac
      # cargo packs it only against versions that crates.io has.
      if [ "$p" = amba-office-tauri ] && [ -n "$engine" ]; then
        echo "$p $v waits for the crates before it: release once more when they are out" >&2; continue
      fi
      section "$(changelog_of "$p")" "$v" | grep -q '[^[:space:]]' || die "the changelog of $p has nothing for $v"
      echo "$p $v"; found=1
    elif [ "$p" != amba-office ] && ! git diff --quiet "$last" -- "$(dir_of "$p")/src" "$(dir_of "$p")/dist"; then
      die "$p changed since $last, but $v is out already: raise its version"
    elif [ "$p" = amba-office ] && ! git diff --quiet "$last" -- src fonts templates schema; then
      die "$p changed since $last, but $v is out already: raise its version"
    fi
  done
  [ -n "$found" ] || die "every version is out already"
}

pack() {
  local out=$1 list p v crates=() target
  mkdir -p "$out"; out=$(cd "$out" && pwd)
  [ -z "$(ls -A "$out")" ] || die "$out is not empty"
  case $out/ in "$PWD"/*) die "$out is in the checkout: cargo packs nothing beside files that git does not know" ;; esac
  list=$(plan); target=${RELEASE_TARGET_DIR:-$(mktemp -d)}
  while read -r p v; do
    if [ "$p" = amba-office-render ]; then
      (cd render-ts && npm ci --ignore-scripts --no-audit --no-fund && rm -rf dist && npm run build)
    fi
    if [ "$p" = amba-office-vue ]; then
      (cd vue && npm ci --ignore-scripts --no-audit --no-fund && npm run build:types)
    fi
    if is_npm "$p"; then
      (cd "$(dir_of "$p")" && npm pack --ignore-scripts --pack-destination "$out")
      node .github/scripts/check-package.mjs "$out/$(file_of "$p" "$v")"
    elif [ "$p" = amba-office-tauri ]; then
      # shellcheck disable=SC2046
      CARGO_TARGET_DIR=$target cargo package --locked $(which_crate "$p")
    else crates+=(-p "$p"); fi
  done <<< "$list"
  if [ ${#crates[@]} -gt 0 ]; then
    # In one command, so that they are compiled against each other and not against the last release.
    CARGO_TARGET_DIR=$target cargo package --locked "${crates[@]}"
  fi
  if ls "$target"/package/*.crate > /dev/null 2>&1; then cp "$target"/package/*.crate "$out/"; fi
  rm -rf "$target"
  echo "$list" > "$out/PLAN"
  (cd "$out" && while read -r p v; do shasum -a 256 "$(file_of "$p" "$v")"; done < PLAN > SHA256)
  cat "$out/SHA256"
}

notes() {
  local list p v
  list=$(cat "${1:-/dev/null}"); [ -n "$list" ] || list=$(plan)
  echo "| Package | Version |"; echo "|---|---|"
  while read -r p v; do
    if is_npm "$p"; then echo "| npm [\`$p\`](https://www.npmjs.com/package/$p/v/$v) | $v |"
    else echo "| crate [\`$p\`](https://crates.io/crates/$p/$v) | $v |"; fi
  done <<< "$list"
  while read -r p v; do echo; echo "# $p $v"; section "$(changelog_of "$p")" "$v"; done <<< "$list"
}

publish() {
  local dir p v f out i target
  dir=$(cd "$1" && pwd); target=$(mktemp -d)
  (cd "$dir" && shasum -a 256 -c SHA256)
  while read -r p v <&3; do
    f=$dir/$(file_of "$p" "$v"); [ "$(version_of "$p")" = "$v" ] || die "$p is not at $v in this checkout"
    out=$(sum_out "$p" "$v")
    if [ -n "$out" ]; then
      [ "$out" = "$(sum_here "$p" "$f")" ] || die "$p $v is out with other bytes"
      echo "out already: $p $v"; continue
    fi
    if is_npm "$p"; then
      case $v in *-*) npm publish "$f" --ignore-scripts --access public --tag next ;; *) npm publish "$f" --ignore-scripts --access public ;; esac
    else
      # shellcheck disable=SC2046
      # cargo packs again when it publishes. Nothing is compiled: `pack` did that with the same bytes.
      CARGO_TARGET_DIR=$target cargo package --locked --no-verify $(which_crate "$p")
      cmp "$target/package/$p-$v.crate" "$f" || die "$p packs to other bytes than before"
      CARGO_TARGET_DIR=$target cargo publish --locked --no-verify $(which_crate "$p")
    fi
    i=0
    while out=$(sum_out "$p" "$v"); [ -z "$out" ]; do
      i=$((i + 1)); [ $i -lt 60 ] || die "$p $v is not to be seen after 10 minutes. Run the failed job again: nothing is published twice"
      sleep 10
    done
    [ "$out" = "$(sum_here "$p" "$f")" ] || die "$p $v is out with other bytes"
    echo "out: $p $v"
  done 3< "$dir/PLAN"
}

github() {
  local dir=$1 sha tag title p v pre=()
  sha=$(git rev-parse HEAD)
  # The version of the engine; when it is not in this release, the first package that is.
  read -r p v < "$dir/PLAN"
  if [ "$p" = amba-office ]; then tag=v$v; else tag=$p-v$v; fi
  title="$p $v"
  case $v in *-*) pre=(--prerelease) ;; esac
  notes "$dir/PLAN" > "$dir/notes.md"
  gh release view "$tag" -R $REPO > /dev/null 2>&1 && { echo "$tag is released already"; return; }
  gh release create "$tag" -R $REPO --target "$sha" --title "$title" --notes-file "$dir/notes.md" ${pre[@]+"${pre[@]}"}
}

case ${1:-} in
  plan) plan ;;
  pack | publish | github) [ $# = 2 ] || die "usage: release.sh $1 <dir>"; "$1" "$2" ;;
  notes) notes ;;
  *) sed -n '2,12p' "$0"; exit 2 ;;
esac
