"""GET-only non-authorizing rehearsal against the existing locked .29 draft.

This script is for a dedicated security rehearsal branch/workflow only. It
does not call publication, upload, tag or signing methods. The fixture
release identity cannot be used by the production main-only signer.
"""
import json
import os
from pathlib import Path
import tempfile
import signed_release as s

BRANCH = "refs/heads/ci/binding-handoff-rehearsal"
FLOW = f"{s.REPO}/.github/workflows/binding-handoff-rehearsal.yml@{BRANCH}"
OLD = "8d729fb57f51d2cf41451f97a627f61881c516bb"
TAG = "v0.1.29"
DRAFT = 495741738
LATEST = 494670903
EXPECTED = {
    "SrezSetup-0.1.29-x64.exe": (18408960, "e95983be4f6df55177ed647b9cbd3c54b22b6ce0592894455036617849368882"),
    "Srez-0.1.29-x64.msi": (16939008, "ee3f057af284dace129cd8f8d874b195d457341c87f95b8e066e310eefb01023"),
    "Srez-Preview-Setup-0.1.29-x64.exe": (16869679, "ecf0b7d1adbf3f190e4707d4980c69fae7692dc92a333690a1dd86f47040d98a"),
}


def main():
    e = os.environ
    s.need(e.get("GITHUB_REPOSITORY") == s.REPO and e.get("GITHUB_REPOSITORY_ID") == str(s.REPO_ID)
           and e.get("GITHUB_REPOSITORY_OWNER_ID") == str(s.OWNER_ID)
           and e.get("GITHUB_EVENT_NAME") == "push" and e.get("GITHUB_REF") == BRANCH
           and e.get("GITHUB_WORKFLOW_REF") == FLOW and e.get("RUNNER_ENVIRONMENT") == "github-hosted"
           and not e.get("ACTIONS_ID_TOKEN_REQUEST_TOKEN") and s.HEX40.fullmatch(e["GITHUB_SHA"]),
           "Not the approved no-authority rehearsal invocation")
    test_commit = e["GITHUB_SHA"]
    s.need(test_commit != OLD, "Rehearsal fixture cannot be the original release commit")
    run, attempt = s.ident(e["GITHUB_RUN_ID"]), s.ident(e["GITHUB_RUN_ATTEMPT"])
    actual_ctx = dict(commit=OLD, tag=TAG, run=run, attempt=attempt)
    s.current_identity(actual_ctx)
    notes = (s.ROOT / "release-notes" / (TAG + ".md")).read_text()
    draft = s.api(f"releases/{DRAFT}")
    latest = s.api("releases/latest")
    s.need(draft["id"] == DRAFT and latest["id"] == LATEST and latest["tag_name"] == "v0.1.27",
           "Actual locked draft or prior stable release changed")
    receipt = s.make_receipt(draft, latest, draft["assets"], actual_ctx, notes)
    assets = {a["name"]: a for a in receipt["assets"]}
    for name, (size, digest) in EXPECTED.items():
        side = (digest + "  " + name + "\n").encode("ascii")
        s.need(assets[name]["size"] == size and assets[name]["digest"] == "sha256:" + digest
               and assets[name + ".sha256"]["size"] == len(side)
               and assets[name + ".sha256"]["digest"] == "sha256:" + s.sha(side),
               "Old draft bytes diverge from already tested run 80")
    # Execute the actual future finalizer's privileged GET-only byte check.
    before = s.get_draft(receipt, actual_ctx, notes)
    s.verify_draft_actual_bytes(receipt, actual_ctx)
    s.need(s.get_draft(receipt, actual_ctx, notes) == before, "Old draft changed during rehearsal GETs")
    native = s.native_name(actual_ctx)
    fixture_ctx = dict(actual_ctx, commit=test_commit)
    fixture_receipt = dict(receipt, commit=test_commit)
    with tempfile.TemporaryDirectory() as work:
        source = Path(work)
        for name in (native, native + ".sha256"):
            a = assets[name]
            raw = s.gh("api", "-H", "Accept: application/octet-stream",
                       f"{s.BASE}/releases/assets/{a['id']}", cap=a["size"])
            s.need(len(raw) == a["size"] and s.sha(raw) == a["digest"][7:],
                   "Read-only fixture native asset differs")
            (source / name).write_bytes(raw)
        s.write_stage_artifact(fixture_receipt, fixture_ctx, s.ROOT / s.STAGE_DIR, source)
    s.need(s.get_draft(receipt, actual_ctx, notes) == before, "Old draft changed after fixture construction")
    ledger = dict(schema="native.binding-stage-rehearsal-nonauthority.v1",
                  old_draft_id=DRAFT, old_draft_tag=TAG, old_draft_commit=OLD,
                  test_commit=test_commit, run=run, attempt=attempt,
                  previous_stable_id=LATEST, previous_stable_tag="v0.1.27",
                  actual_assets=receipt["assets"], no_publication=True)
    (s.ROOT / "native-binding-stage-rehearsal-ledger.json").write_text(json.dumps(ledger,sort_keys=True)+"\n")
    print("GET-only rehearsal verified all six actual locked draft assets; exact draft/tag/Latest untouched.")
    print("NON-AUTHORITY: original draft", OLD, "fixture commit", test_commit)


if __name__ == "__main__":
    main()
