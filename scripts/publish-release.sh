#!/usr/bin/env bash
set -euo pipefail

[[ "${GITHUB_REPOSITORY:?}" == native-rs/srez && "${GITHUB_REF:?}" == refs/heads/main ]]
[[ "${GITHUB_SHA:?}" =~ ^[0-9a-f]{40}$ && "${GITHUB_RUN_ID:?}" =~ ^[0-9]+$ ]]
[[ "${GITHUB_REPOSITORY_ID:?}" =~ ^[0-9]+$ ]]
repository="$GITHUB_REPOSITORY"
cd "$(dirname "$0")/.."
version="$(cat release-version)"
[[ "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]
tag="v$version"
notes="$PWD/release-notes/$tag.md"
test -s "$notes"
grep -Eq '^[-*] [^[:space:]]' "$notes"

stable_msi="Srez-$version-x64.msi"
stable_exe="SrezSetup-$version-x64.exe"
preview_exe="Srez-Preview-Setup-$version-x64.exe"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT

fetch_artifact() {
    local id="$1" digest="${2#sha256:}" name="$3"
    [[ "$id" =~ ^[0-9]+$ && "$digest" =~ ^[0-9a-f]{64}$ ]]
    local path="repos/$repository/actions/artifacts/$id"
    gh api "$path" > "$work/$name.metadata.json"
    jq -e --arg name "$name" --arg digest "sha256:$digest" --arg sha "$GITHUB_SHA" \
        --argjson id "$id" --argjson run "$GITHUB_RUN_ID" --argjson repo "$GITHUB_REPOSITORY_ID" \
        '.id == $id and .name == $name and (.expired | not) and .digest == $digest
         and .workflow_run.id == $run and .workflow_run.repository_id == $repo
         and .workflow_run.head_repository_id == $repo and .workflow_run.head_branch == "main"
         and .workflow_run.head_sha == $sha' "$work/$name.metadata.json"
    gh api "$path/zip" > "$work/$name.zip"
    test "$(wc -c < "$work/$name.zip")" -eq "$(jq -r .size_in_bytes "$work/$name.metadata.json")"
    printf '%s  %s\n' "$digest" "$work/$name.zip" | sha256sum -c
}

fetch_artifact "${STABLE_ARTIFACT_ID:?}" "${STABLE_ARTIFACT_DIGEST:?}" srez-windows
fetch_artifact "${PREVIEW_ARTIFACT_ID:?}" "${PREVIEW_ARTIFACT_DIGEST:?}" preview-setup
cd "$work"
python3 - "$stable_msi" "$stable_exe" "$preview_exe" <<'PY'
import sys
import zipfile

stable_msi, stable_exe, preview_exe = sys.argv[1:]
for archive, expected in (("srez-windows.zip", [stable_msi, stable_exe]), ("preview-setup.zip", [preview_exe])):
    with zipfile.ZipFile(archive) as source:
        if sorted(source.namelist()) != sorted(expected):
            raise SystemExit(f"Unexpected files in {archive}")
        for name in expected:
            item = source.getinfo(name)
            if not (4096 <= item.file_size <= 200 * 1024 * 1024):
                raise SystemExit(f"Invalid size of {name}")
            with source.open(item) as payload, open(name, "xb") as target:
                target.write(payload.read())
PY

files=()
for file in "$stable_msi" "$stable_exe" "$preview_exe"; do
    sha256sum "$file" > "$file.sha256"
    files+=("$file" "$file.sha256")
done

# Never move a tag or promote a different source tree: the ordinary release
# and all three installers must refer to the current tested main commit.
main_unchanged() {
    test "$(gh api "repos/$repository/commits/main" --jq .sha)" = "$GITHUB_SHA"
}
main_unchanged
tagged="$(gh api "repos/$repository/commits/$tag" --jq .sha 2>/dev/null || true)"
if [[ -z "$tagged" ]]; then
    gh api --method POST "repos/$repository/git/refs" -f ref="refs/tags/$tag" -f sha="$GITHUB_SHA" >/dev/null
fi
test "$(gh api "repos/$repository/commits/$tag" --jq .sha)" = "$GITHUB_SHA"

if ! gh release view "$tag" --repo "$repository" --json apiUrl,isDraft,isPrerelease > release.json; then
    gh release create "$tag" --repo "$repository" --verify-tag --draft --title "Srez $version" --notes-file "$notes"
    gh release view "$tag" --repo "$repository" --json apiUrl,isDraft,isPrerelease > release.json
fi
# An old Preview release keeps its tag, assets and notes untouched. This
# publisher only handles new regular releases and their own verified drafts.
jq -e '.isPrerelease == false' release.json
draft="$(jq -er '.isDraft | tostring' release.json)"
release_url="$(jq -er .apiUrl release.json)"
release_id="${release_url#https://api.github.com/repos/$repository/releases/}"
[[ "$release_id" =~ ^[0-9]+$ ]]
release_api="repos/$repository/releases/$release_id"
gh api "$release_api/assets?per_page=100" > assets.json

verify_assets() {
    python3 - "$1" "${files[@]}" <<'PY'
import hashlib
import json
import pathlib
import sys

mode, *names = sys.argv[1:]
published = json.loads(pathlib.Path("assets.json").read_text())
for name in names:
    items = [item for item in published if item.get("name") == name]
    if not items and mode == "allow-missing":
        print(name)
        continue
    f = pathlib.Path(name)
    digest = "sha256:" + hashlib.sha256(f.read_bytes()).hexdigest()
    if (len(items) != 1 or items[0].get("state") != "uploaded"
            or items[0].get("size") != f.stat().st_size or items[0].get("digest") != digest):
        raise SystemExit(f"Release asset conflict: {name}")
PY
}

if [[ "$draft" == true ]]; then
    test "$(gh api "$release_api" --jq .body)" = "$(cat "$notes")"
    missing="$(verify_assets allow-missing)"
    if [[ -n "$missing" ]]; then
        mapfile -t to_upload <<< "$missing"
        gh release upload "$tag" --repo "$repository" "${to_upload[@]}"
    fi
    gh api "$release_api/assets?per_page=100" > assets.json
    verify_assets strict
    main_unchanged
    test "$(gh api "repos/$repository/commits/$tag" --jq .sha)" = "$GITHUB_SHA"
    gh release edit "$tag" --repo "$repository" --verify-tag --draft=false --latest
    test "$(gh api "repos/$repository/releases/latest" --jq .tag_name)" = "$tag"
else
    verify_assets strict
    echo "Verified existing regular release $tag; no changes made."
fi
gh release view "$tag" --repo "$repository" --json url,assets,isDraft,isPrerelease
