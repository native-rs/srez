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
# All new versions from 0.1.28 onward require the signed-manifest transaction.
# Never let a manual build or the legacy stage path bypass the signature gate.
signed=false
IFS=. read -r major minor patch <<< "$version"
if (( major > 0 || minor > 1 || (minor == 1 && patch >= 28) )); then
    signed=true
    [[ "${GITHUB_EVENT_NAME:?}" == push && "$GITHUB_REPOSITORY_ID" == 1491166455 && "${GITHUB_REPOSITORY_OWNER_ID:?}" == 367345899 ]]
    [[ "${GITHUB_RUN_ATTEMPT:?}" =~ ^[1-9][0-9]*$ ]]
    test -n "${GITHUB_OUTPUT:?}"
    echo 'draft_ready=false' >> "$GITHUB_OUTPUT"
fi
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

fetch_artifact "${STABLE_ARTIFACT_ID:?}" "${STABLE_ARTIFACT_DIGEST:?}" "srez-windows-attempt-${GITHUB_RUN_ATTEMPT:?}"
fetch_artifact "${PREVIEW_ARTIFACT_ID:?}" "${PREVIEW_ARTIFACT_DIGEST:?}" "preview-setup-attempt-${GITHUB_RUN_ATTEMPT:?}"
cd "$work"
python3 - "$stable_msi" "$stable_exe" "$preview_exe" <<'PY'
import sys
import os
import zipfile

stable_msi, stable_exe, preview_exe = sys.argv[1:]
for archive, expected in ((f"srez-windows-attempt-{os.environ['GITHUB_RUN_ATTEMPT']}.zip", [stable_msi, stable_exe]), (f"preview-setup-attempt-{os.environ['GITHUB_RUN_ATTEMPT']}.zip", [preview_exe])):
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
    gh api "repos/$repository/git/ref/heads/main" | jq -e --arg sha "$GITHUB_SHA" \
        '.ref == "refs/heads/main" and .object.type == "commit" and .object.sha == $sha' >/dev/null
}
tag_ref="refs/tags/$tag"
tag_endpoint="repos/$repository/git/ref/tags/$tag"

read_tag_target() {
    local protocol="" status="" kind sha depth
    if ! gh api --include "$tag_endpoint" > tag-response.txt 2> tag-error.txt; then
        # gh can print the JSON error body to stdout even when it exits nonzero.
        read -r protocol status _ < tag-response.txt || true
        if [[ "$protocol" == HTTP/* && "$status" == 404 ]]; then
            return 44
        fi
        cat tag-error.txt >&2
        echo "Could not read exact tag reference $tag_ref." >&2
        return 2
    fi
    # --include puts HTTP headers first. The exact ref avoids resolving a branch
    # that happens to have the release tag's name.
    awk 'body { print; next } /^\r?$/ { body=1 }' tag-response.txt > tag.json
    jq -e --arg ref "$tag_ref" '.ref == $ref' tag.json >/dev/null || return 2

    # Accept both lightweight and annotated tags, but never move an existing ref.
    for ((depth=0; depth<8; depth++)); do
        kind="$(jq -er '.object.type' tag.json)" || return 2
        sha="$(jq -er '.object.sha | select(test("^[0-9a-f]{40}$"))' tag.json)" || return 2
        case "$kind" in
            commit)
                tag_sha="$sha"
                return 0
                ;;
            tag)
                gh api "repos/$repository/git/tags/$sha" > tag.json || return 2
                jq -e --arg sha "$sha" '.sha == $sha' tag.json >/dev/null || return 2
                ;;
            *) return 2 ;;
        esac
    done
    echo "Could not peel tag $tag_ref within eight objects." >&2
    return 2
}

verify_tag() {
    read_tag_target || return $?
    if [[ "$tag_sha" != "$GITHUB_SHA" ]]; then
        echo "Tag $tag_ref points to $tag_sha, not the tested commit $GITHUB_SHA." >&2
        return 2
    fi
}

verify_published_ancestor() {
    local ancestor="$1" release_url release_id
    gh api "repos/$repository/compare/$ancestor...$GITHUB_SHA?per_page=1" > comparison.json
    jq -e --arg sha "$ancestor" \
        '.status == "ahead" and .base_commit.sha == $sha and .merge_base_commit.sha == $sha' comparison.json >/dev/null

    # A maintenance commit can rebuild the same version non-deterministically.
    # Do not compare those fresh bytes with the already-published release.
    gh release view "$tag" --repo "$repository" --json apiUrl,isDraft,isPrerelease,publishedAt,tagName > existing-release.json
    jq -e --arg tag "$tag" \
        '.tagName == $tag and .isDraft == false and .isPrerelease == false and
        (.publishedAt | type == "string" and length > 0)' existing-release.json >/dev/null
    release_url="$(jq -er .apiUrl existing-release.json)"
    release_id="${release_url#https://api.github.com/repos/$repository/releases/}"
    [[ "$release_id" =~ ^[0-9]+$ ]]
    gh api "repos/$repository/releases/$release_id/assets?per_page=100" > existing-assets.json
    expected_published=("${files[@]}")
    if [[ "$signed" == true ]]; then
        expected_published+=(native.binding-release.v1.json native.binding-release.v1.sigstore.json)
    fi
    python3 - "${expected_published[@]}" <<'PYASSET'
import json
import pathlib
import re
import sys

assets = json.loads(pathlib.Path("existing-assets.json").read_text())
for name in sys.argv[1:]:
    matches = [asset for asset in assets if asset.get("name") == name]
    if len(matches) != 1:
        raise SystemExit(f"Expected exactly one published asset: {name}")
    asset = matches[0]
    size = asset.get("size")
    digest = asset.get("digest")
    if (asset.get("state") != "uploaded" or type(size) is not int or size <= 0
            or not isinstance(digest, str) or not re.fullmatch(r"sha256:[0-9a-f]{64}", digest)):
        raise SystemExit(f"Invalid published asset metadata: {name}")
PYASSET
    main_unchanged
    read_tag_target
    test "$tag_sha" = "$ancestor"
    echo "Verified existing regular release $tag on ancestor $ancestor; no changes made."
}

main_unchanged
if [[ "$signed" == true ]]; then
    # Refuse to create an older draft/tag after another version became Latest.
    gh api "repos/$repository/releases/latest" > preflight-latest.json
    python3 - "$tag" <<'PYLATEST'
import json,re,sys
d=json.load(open("preflight-latest.json"))
def version(tag):
    m=re.fullmatch(r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)",tag)
    if not m: raise SystemExit("Unexpected Latest release tag")
    return tuple(map(int,m.groups()))
if d["draft"] is not False or d["prerelease"] is not False or version(d["tag_name"]) > version(sys.argv[1]):
    raise SystemExit("Latest changed or would be downgraded")
PYLATEST
fi
# .26 is the only release coordinated with a migration of Hub's version-specific pins.
# Never stage from a manual/PR rebuild; keep already-published maintenance checks intact.
if [[ "$tag" == v0.1.26 ]]; then
    current="$(gh api "repos/$repository/releases/latest" --jq .tag_name)"
    if [[ "$current" != "$tag" ]]; then
        [[ "$current" == v0.1.25 && "${GITHUB_EVENT_NAME:?}" == push ]]
        test "$(gh api "repos/$repository/releases/latest" --jq .id)" = 488984907
    fi
fi
if read_tag_target; then
    if [[ "$tag_sha" != "$GITHUB_SHA" ]]; then
        verify_published_ancestor "$tag_sha"
        exit 0
    fi
else
    [[ $? == 44 ]] || exit 1
    main_unchanged
    if gh api --method POST "repos/$repository/git/refs" -f ref="$tag_ref" -f sha="$GITHUB_SHA" > created-tag.json; then
        jq -e --arg ref "$tag_ref" --arg sha "$GITHUB_SHA" \
            '.ref == $ref and .object.type == "commit" and .object.sha == $sha' created-tag.json >/dev/null
    else
        # A concurrent publisher may have created the same ref. Only accept
        # a read-back proving the exact ref points to our tested commit.
        echo "Tag creation did not succeed; checking whether the ref already exists." >&2
    fi

    tag_verified=false
    for delay in 0 1 2 4 8; do
        [[ "$delay" == 0 ]] || sleep "$delay"
        if verify_tag; then
            tag_verified=true
            break
        else
            [[ $? == 44 ]] || exit 1
        fi
    done
    if [[ "$tag_verified" != true ]]; then
        echo "Could not verify $tag_ref after tag creation." >&2
        exit 1
    fi
fi

if ! gh release view "$tag" --repo "$repository" --json apiUrl,isDraft,isPrerelease > release.json; then
    if [[ "$signed" == true ]]; then
        # The exact tag already exists; explicitly bind the draft target to the
        # tested SHA as well. A named-branch target is not accepted by the signer.
        gh api --method POST "repos/$repository/releases" -f tag_name="$tag" \
            -f target_commitish="$GITHUB_SHA" -f name="Srez $version" \
            -F draft=true -F prerelease=false -f "body=$(cat "$notes")" > created-release.json
        jq -e --arg sha "$GITHUB_SHA" --arg tag "$tag" \
            '.draft and (.prerelease|not) and .tag_name==$tag and .target_commitish==$sha' created-release.json
    else
        gh release create "$tag" --repo "$repository" --verify-tag --draft --title "Srez $version" --notes-file "$notes"
    fi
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
        if [[ "$signed" == true ]]; then
            # Numeric ID prevents another draft under this tag from receiving files.
            for file in "${to_upload[@]}"; do
                main_unchanged
                verify_tag
                gh api "$release_api" --jq .draft | grep -Fx true
                python3 "$GITHUB_WORKSPACE/scripts/signed_release.py" upload-stage "$release_id" "$file"
            done
        else
            gh release upload "$tag" --repo "$repository" "${to_upload[@]}"
        fi
    fi
    gh api "$release_api/assets?per_page=100" > assets.json
    verify_assets strict
    main_unchanged
    verify_tag
    if [[ "$tag" == v0.1.26 ]]; then
        python3 "$GITHUB_WORKSPACE/scripts/srez026_stage.py" record "$release_id" "$work"
        exit 0
    fi
    if [[ "$signed" == true ]]; then
        # No promotion here. Seal exact six asset identities, native setup
        # and checksum in an immutable same-attempt artifact for read-only
        # signer. The privileged finalizer rehashes all actual draft bytes.
        gh api "$release_api" > draft-state.json
        gh api "repos/$repository/releases/latest" > previous-latest.json
        python3 "$GITHUB_WORKSPACE/scripts/signed_release.py" stage \
            draft-state.json previous-latest.json assets.json "$notes"
        echo "Staged $tag (ID $release_id); publication requires a verified signed manifest."
        exit 0
    fi
    gh release edit "$tag" --repo "$repository" --verify-tag --draft=false --latest
    test "$(gh api "repos/$repository/releases/latest" --jq .tag_name)" = "$tag"
else
    verify_assets strict
    echo "Verified existing regular release $tag; no changes made."
fi
gh release view "$tag" --repo "$repository" --json url,assets,isDraft,isPrerelease
