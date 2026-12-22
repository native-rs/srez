"""One-off v0.1.26 coordination. Helpers only read the API; the workflow promotes."""
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import zipfile

REPO = "native-rs/srez"
REPO_ID = 1491166455
BASE_ID = 488984907
BASE_SHA = "b6fb602cacbde2383fc8c0fc394dd5584d774f02"
# Exact canonical six public v0.1.25 asset IDs, sizes and digests, independently checked.
BASE_BUNDLE_SHA256 = "d0ab150d553b40fc9ed4bb010cb7e8324e40820ad40a2e5e9bcca23dfe396175"
TAG, PREVIOUS = "v0.1.26", "v0.1.25"
RECEIPT = "srez-0.1.26-held.json"
ARTIFACT = "srez-0.1.26-held-receipt"
ROOT = Path(__file__).resolve().parents[1]


def need(value, message):
    if not value:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def canonical(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n").encode()


def pos(s):
    need(re.fullmatch(r"[1-9][0-9]{0,18}", str(s)), "Expected a positive numeric ID")
    return int(s)


def checksum(s, width=64):
    need(isinstance(s, str) and re.fullmatch(r"[a-f0-9]{%s}" % width, s), "Invalid digest")
    return s


def api(path, raw=False):
    data = subprocess.check_output(["gh", "api", "repos/" + REPO + "/" + path])
    return data if raw else json.loads(data)


def names(tag):
    v = tag[1:]
    payloads = [f"Srez-{v}-x64.msi", f"SrezSetup-{v}-x64.exe", f"Srez-Preview-Setup-{v}-x64.exe"]
    return sorted(payloads + [n + ".sha256" for n in payloads])


def assets(rows, tag):
    need(isinstance(rows, list) and sorted(r["name"] for r in rows) == names(tag),
         "Expected exactly the three packages and their three sidecars")
    result = []
    for r in sorted(rows, key=lambda a: a["name"]):
        need(r["state"] == "uploaded" and type(r["size"]) is int and r["size"] > 0,
             "Incomplete Release asset")
        need(isinstance(r["digest"], str) and r["digest"].startswith("sha256:"), "Missing GitHub digest")
        result.append(dict(name=r["name"], id=pos(r["id"]), bytes=r["size"], sha256=checksum(r["digest"][7:])))
    need(len({r["id"] for r in result}) == 6, "Repeated Release asset ID")
    return result


def tag_head(tag):
    r = api("git/ref/tags/" + tag)
    need(r["ref"] == "refs/tags/" + tag and r["object"]["type"] == "commit", "Unexpected tag reference")
    return checksum(r["object"]["sha"], 40)


def snapshot(rid, commit, run, recorded_files=None, promoted=False):
    need(os.environ["GITHUB_REPOSITORY"] == REPO and pos(os.environ["GITHUB_REPOSITORY_ID"]) == REPO_ID
         and os.environ["GITHUB_REF"] == "refs/heads/main", "Wrong repository or branch")
    need((ROOT / "release-version").read_text().strip() == TAG[1:], "Source is not v0.1.26")
    need(api("commits/main")["sha"] == commit == os.environ["GITHUB_SHA"] and tag_head(TAG) == commit,
         "Staged commit, current main and v0.1.26 must match")
    latest = api("releases/latest")
    if promoted:
        need(latest["id"] == rid and latest["tag_name"] == TAG, "Promoted release is not Latest")
    base = api(f"releases/{BASE_ID}") if promoted else latest
    need(base["id"] == BASE_ID and base["tag_name"] == PREVIOUS and base["draft"] is False
         and base["prerelease"] is False and tag_head(PREVIOUS) == BASE_SHA, "Previous stable release changed")
    oldfiles = assets(api(f"releases/{BASE_ID}/assets?per_page=100"), PREVIOUS)
    need(sha(canonical(oldfiles)) == BASE_BUNDLE_SHA256, "The six published .25 assets have changed")
    draft = api(f"releases/{rid}")
    need(draft["id"] == rid and draft["tag_name"] == TAG and draft["draft"] is (not promoted)
         and draft["prerelease"] is False, "Target is not the requested regular .26 release in the expected state")
    notes = (ROOT / "release-notes" / (TAG + ".md")).read_text().rstrip("\n")
    need(draft["body"].rstrip("\n") == notes, "Staged notes differ from tracked notes")
    newfiles = assets(api(f"releases/{rid}/assets?per_page=100"), TAG)
    if recorded_files is not None:
        for x in newfiles:
            data = (recorded_files / x["name"]).read_bytes()
            need(len(data) == x["bytes"] and sha(data) == x["sha256"], "Draft differs from tested main bytes")
    return dict(schema="srez.held.v1", repository=REPO_ID, commit=commit, source_run=run,
                base=dict(id=BASE_ID, tag=PREVIOUS, commit=BASE_SHA, assets=oldfiles),
                draft=dict(id=rid, tag=TAG, assets=newfiles, notes_sha256=sha(notes.encode())))


def record(rid, work):
    need(os.environ["GITHUB_EVENT_NAME"] == "push", "Staging requires a main push run")
    value = snapshot(rid, checksum(os.environ["GITHUB_SHA"], 40), pos(os.environ["GITHUB_RUN_ID"]), work)
    data = canonical(value)
    (Path(os.environ["GITHUB_WORKSPACE"]) / RECEIPT).write_bytes(data)
    print(f"Held {TAG}: release_id={rid}, run={value['source_run']}, commit={value['commit']}, receipt_sha256={sha(data)}")
    print("Previous Latest remains " + PREVIOUS + "; no publication occurred.")


def read_attestation(run, commit):
    r = api(f"actions/runs/{run}")
    need(r["id"] == run and r["repository"]["id"] == REPO_ID and r["head_repository"]["id"] == REPO_ID
         and r["path"] == ".github/workflows/release.yml" and r["event"] == "push"
         and r["head_branch"] == "main" and r["head_sha"] == commit
         and r["status"] == "completed" and r["conclusion"] == "success", "Staging run is not an exact green main run")
    rows = api(f"actions/runs/{run}/artifacts?name={ARTIFACT}&per_page=100")
    need(rows["total_count"] == 1 and len(rows["artifacts"]) == 1, "Missing or ambiguous staging receipt")
    a = rows["artifacts"][0]
    need(a["name"] == ARTIFACT and not a["expired"] and a["workflow_run"]["id"] == run
         and a["workflow_run"]["repository_id"] == REPO_ID and a["workflow_run"]["head_repository_id"] == REPO_ID
         and a["workflow_run"]["head_branch"] == "main" and a["workflow_run"]["head_sha"] == commit
         and 0 < a["size_in_bytes"] <= 65536, "Receipt provenance or size mismatch")
    blob = api(f"actions/artifacts/{pos(a['id'])}/zip", raw=True)
    need(len(blob) == a["size_in_bytes"] and "sha256:" + sha(blob) == a["digest"], "Receipt archive was altered")
    with zipfile.ZipFile(io.BytesIO(blob)) as z:
        need(z.namelist() == [RECEIPT] and 0 < z.getinfo(RECEIPT).file_size <= 32768, "Unexpected receipt archive")
        return z.read(RECEIPT)


def guard(run, rid, commit, receipt_hash, promoted=False):
    need(os.environ["GITHUB_EVENT_NAME"] == "workflow_dispatch", "Manual promotion only")
    recorded = read_attestation(run, commit)
    need(sha(recorded) == receipt_hash, "Operator receipt digest mismatch")
    current = canonical(snapshot(rid, commit, run, promoted=promoted))
    need(recorded == current, "Release/asset identities, bytes, baseline or notes changed after staging")


if __name__ == "__main__":
    if sys.argv[1] == "record" and len(sys.argv) == 4:
        record(pos(sys.argv[2]), Path(sys.argv[3]))
    elif sys.argv[1] in ("guard", "after") and len(sys.argv) == 6:
        guard(pos(sys.argv[2]), pos(sys.argv[3]), checksum(sys.argv[4], 40), checksum(sys.argv[5]), sys.argv[1] == "after")
        print("Exact held draft and previous Latest verified.")
    else:
        raise SystemExit("Expected record or guard")
