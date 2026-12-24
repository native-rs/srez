"""Stage/promotion gate for Srez native-setup binding attestations.

No new authority is granted here. The immutable SDK workflow signs its exact
installed evidence, while this finalizer independently verifies the signature,
the original draft and all of its assets before making the same ID public.
"""
import hashlib
import io
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request
import zipfile

REPO = "native-rs/srez"
REPO_ID = 1491166455
OWNER_ID = 367345899
BASE = f"repos/{REPO}"
MANIFEST = "native.binding-release.v1.json"
BUNDLE = "native.binding-release.v1.sigstore.json"
STAGE = "native.binding-stage.v1.json"
STAGE_DIR = "binding-release-stage"
# This literal is set to the coordinated, reviewed immutable SDK workflow commit
# before the draft PR runs. Do not accept caller-controlled signer identities.
SIGNER = "ead52698112592b8d5b1f03f4234eea478f3d260"
WORKFLOW = ".github/workflows/release-binding-attest.yml"
HEX40 = re.compile(r"[0-9a-f]{40}\Z")
HEX64 = re.compile(r"[0-9a-f]{64}\Z")
TAG = re.compile(r"v(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\Z")
MAX_ZIP = 256 * 1024
MAX_MANIFEST = 32 * 1024
MAX_BUNDLE = 128 * 1024
MAX_STAGE_ZIP = 97 * 1024 * 1024
MAX_STAGE_RECEIPT = 32 * 1024
MAX_NATIVE_INSTALLER = 96 * 1024 * 1024
ROOT = pathlib.Path(__file__).resolve().parents[1]
FIELDS = ("id", "name", "size", "digest", "state")
PROOF_FIELDS = {
    "component", "protocol", "repo", "repo_id", "release_id", "tag", "commit",
    "prerelease", "family", "arp", "publisher", "asset", "asset_id",
    "asset_bytes", "asset_sha256", "exe", "exe_bytes", "exe_sha256",
    "attestation_run", "attestation_attempt", "attestation_job",
    "attestation_artifact", "attestation_sha256",
    "stage_job", "stage_artifact", "stage_sha256", "stage_receipt_sha256",
}


def need(value, message):
    if not value:
        raise ValueError(message)


def strict_pairs(pairs):
    data = {}
    for key, value in pairs:
        need(key not in data, f"Duplicate JSON key: {key}")
        data[key] = value
    return data


def decode(raw):
    return json.loads(raw, object_pairs_hook=strict_pairs,
                      parse_constant=lambda _: (_ for _ in ()).throw(ValueError("Nonfinite JSON")))


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def pos(num):
    return type(num) is int and num > 0


def ident(raw):
    need(re.fullmatch(r"[1-9][0-9]*", raw), "Expected numeric identity")
    return int(raw)


def context():
    env = os.environ
    need(env["GITHUB_REPOSITORY"] == REPO and ident(env["GITHUB_REPOSITORY_ID"]) == REPO_ID
         and ident(env["GITHUB_REPOSITORY_OWNER_ID"]) == OWNER_ID
         and env["GITHUB_REF"] == "refs/heads/main" and env["GITHUB_EVENT_NAME"] == "push",
         "Only exact Srez main push is eligible")
    commit = env["GITHUB_SHA"]
    need(HEX40.fullmatch(commit), "Invalid tested commit")
    tag = "v" + (ROOT / "release-version").read_text().strip()
    need(TAG.fullmatch(tag) and version(tag) >= (0, 1, 28), "Invalid signed release version")
    return dict(commit=commit, tag=tag, run=ident(env["GITHUB_RUN_ID"]),
                attempt=ident(env["GITHUB_RUN_ATTEMPT"]))


def version(tag):
    return tuple(map(int, TAG.fullmatch(tag).groups()))


def names(tag):
    v = tag[1:]
    installers = [f"Srez-{v}-x64.msi", f"SrezSetup-{v}-x64.exe", f"Srez-Preview-Setup-{v}-x64.exe"]
    return sorted(f for n in installers for f in (n, n + ".sha256"))


def record_assets(rows, expected):
    need(type(rows) is list and sorted(r["name"] for r in rows) == sorted(expected),
         "Unexpected, missing or duplicate assets")
    assets = []
    for row in rows:
        rec = {k: row[k] for k in FIELDS}
        need(pos(rec["id"]) and pos(rec["size"]) and rec["state"] == "uploaded"
             and isinstance(rec["digest"], str)
             and re.fullmatch(r"sha256:[0-9a-f]{64}", rec["digest"]), "Invalid release asset")
        assets.append(rec)
    need(len({a["id"] for a in assets}) == len(assets), "Duplicate asset ID")
    return sorted(assets, key=lambda a: a["name"])


def release_ok(data, ctx, notes, draft=True):
    need(pos(data["id"]) and data["tag_name"] == ctx["tag"]
         and data["target_commitish"] == ctx["commit"] and data["draft"] is draft
         and data["prerelease"] is False
         and data["body"].rstrip("\n") == notes.rstrip("\n"), "Release changed")
    if not draft:
        need(bool(data.get("published_at")), "Release is not publicly published")


def make_receipt(data, latest, assets, ctx, notes):
    release_ok(data, ctx, notes)
    need(latest["draft"] is False and latest["prerelease"] is False and pos(latest["id"])
         and TAG.fullmatch(latest["tag_name"]) and version(latest["tag_name"]) < version(ctx["tag"]),
         "Cannot replace or downgrade the current stable Latest")
    staged = record_assets(assets, names(ctx["tag"]))
    need(record_assets(data["assets"], names(ctx["tag"])) == staged, "Draft asset snapshot changed")
    return {**ctx, "release_id": data["id"], "previous_id": latest["id"],
            "previous_tag": latest["tag_name"], "assets": staged}


def validate_receipt(receipt, ctx):
    need(set(receipt) == set(ctx) | {"release_id", "previous_id", "previous_tag", "assets"},
         "Invalid stage receipt")
    need(all(type(receipt[k]) is type(v) and receipt[k] == v for k, v in ctx.items())
         and pos(receipt["release_id"]) and pos(receipt["previous_id"])
         and receipt["release_id"] != receipt["previous_id"]
         and TAG.fullmatch(receipt["previous_tag"])
         and version(receipt["previous_tag"]) < version(ctx["tag"]), "Stage/run mismatch")
    need(record_assets(receipt["assets"], names(ctx["tag"])) == receipt["assets"], "Invalid staged assets")


def draft_check(release, latest, receipt, ctx, notes, additional=()):
    release_ok(release, ctx, notes)
    need(release["id"] == receipt["release_id"] and latest["id"] == receipt["previous_id"]
         and latest["tag_name"] == receipt["previous_tag"] and latest["draft"] is False
         and latest["prerelease"] is False, "Draft identity or Latest changed")
    expected = names(ctx["tag"]) + list(additional)
    assets = record_assets(release["assets"], expected)
    need([a for a in assets if a["name"] not in additional] == receipt["assets"],
         "Staged installer or sidecar metadata changed")
    return assets


def validate_manifest(raw, receipt, ctx):
    need(0 < len(raw) <= MAX_MANIFEST, "Manifest exceeds bounded format")
    doc = decode(raw)
    need(set(doc) == {"schema", "sdk_rev", "bridge_rev", "proof"}
         and doc["schema"] == "native.binding-release.v1"
         and HEX40.fullmatch(doc["sdk_rev"]) and HEX40.fullmatch(doc["bridge_rev"]), "Invalid manifest schema")
    p = doc["proof"]
    need(set(p) == PROOF_FIELDS, "Unexpected proof fields")
    expected = dict(component="native.srez", protocol="windows.snipping.sync.v1", repo=REPO,
                    repo_id=REPO_ID, family="native-setup", arp="native.Srez.Preview_is1",
                    publisher="native.", exe="Srez.exe", release_id=receipt["release_id"],
                    tag=ctx["tag"], commit=ctx["commit"], prerelease=False,
                    attestation_run=ctx["run"], attestation_attempt=ctx["attempt"])
    need(all(type(p[k]) is type(v) and p[k] == v for k, v in expected.items()),
         "Wrong owner, release or workflow attempt")
    asset = next(a for a in receipt["assets"] if a["name"] == f"Srez-Preview-Setup-{ctx['tag'][1:]}-x64.exe")
    need(p["asset"] == asset["name"] and p["asset_id"] == asset["id"]
         and p["asset_bytes"] == asset["size"] and p["asset_sha256"] == asset["digest"][7:]
         and pos(p["asset_id"]) and pos(p["asset_bytes"])
         and p["asset_bytes"] <= 96*1024*1024 and pos(p["exe_bytes"])
         and p["exe_bytes"] <= 96*1024*1024 and HEX64.fullmatch(p["exe_sha256"])
         and pos(p["attestation_job"]) and pos(p["attestation_artifact"])
         and HEX64.fullmatch(p["attestation_sha256"])
         and pos(p["stage_job"]) and pos(p["stage_artifact"])
         and HEX64.fullmatch(p["stage_sha256"]) and HEX64.fullmatch(p["stage_receipt_sha256"]),
         "Wrong installer, installed evidence or stage proof")
    return doc


def verify_result(raw, manifest, ctx):
    # Only gh's independently cryptographically VERIFIED certificate claims
    # are used as authority. Never rely on unsigned bundle/predicate metadata.
    results = decode(raw)
    need(type(results) is list and len(results) == 1, "Ambiguous verification result")
    v = results[0]["verificationResult"]
    cert = v["signature"]["certificate"]
    uri = f"https://github.com/native-rs/sdk/{WORKFLOW}@{SIGNER}"
    caller = f"https://github.com/{REPO}/.github/workflows/release.yml@refs/heads/main"
    invocation = f"https://github.com/{REPO}/actions/runs/{ctx['run']}/attempts/{ctx['attempt']}"
    expected = {
        "subjectAlternativeName": uri, "buildSignerURI": uri, "buildSignerDigest": SIGNER,
        "issuer": "https://token.actions.githubusercontent.com", "runnerEnvironment": "github-hosted",
        "sourceRepositoryURI": f"https://github.com/{REPO}", "sourceRepositoryDigest": ctx["commit"],
        "sourceRepositoryRef": "refs/heads/main", "sourceRepositoryIdentifier": str(REPO_ID),
        "sourceRepositoryOwnerURI": "https://github.com/native-rs", "sourceRepositoryOwnerIdentifier": str(OWNER_ID),
        "sourceRepositoryVisibilityAtSigning": "public", "buildConfigURI": caller,
        "buildConfigDigest": ctx["commit"], "buildTrigger": "push", "runInvocationURI": invocation,
    }
    need(all(cert.get(k) == expected[k] for k in expected), "Wrong verified certificate identity")
    st = v["statement"]
    need(st["_type"] == "https://in-toto.io/Statement/v1" and st["predicateType"] == "https://slsa.dev/provenance/v1"
         and st["subject"] == [{"name": MANIFEST, "digest": {"sha256": sha(manifest)}}],
         "Wrong signed subject")
    need(any(x["type"] == "Tlog" and x["uri"] in ("https://rekor.sigstore.dev", "https://log2025-1.rekor.sigstore.dev")
             for x in v["verifiedTimestamps"]), "No authenticated public Rekor timestamp")


def signed_bytes(raw, manifest_sha, bundle_sha):
    need(len(raw) <= MAX_ZIP, "Signed proof ZIP too large")
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        need(sorted(z.namelist()) == sorted([MANIFEST, BUNDLE]), "Unexpected signed artifact files")
        data = {}
        for file, cap, digest in [(MANIFEST, MAX_MANIFEST, manifest_sha), (BUNDLE, MAX_BUNDLE, bundle_sha)]:
            info = z.getinfo(file)
            need(0 < info.file_size <= cap, "Oversized signed proof file")
            data[file] = z.read(info)
            need(len(data[file]) == info.file_size and sha(data[file]) == digest, "Signed proof file SHA mismatch")
        return data


def gh(*args, cap=2*1024*1024):
    # Never use an asset-provided URL; gh api is scoped to the pinned repository.
    with subprocess.Popen(["gh", *args], stdout=subprocess.PIPE) as p:
        raw = p.stdout.read(cap + 1)
        if len(raw) > cap:
            p.kill()
            p.wait()
            raise ValueError("GitHub output exceeded size cap")
        need(p.wait() == 0, "GitHub command failed")
        return raw


def api(endpoint, *args, cap=2*1024*1024):
    return decode(gh("api", *args, f"{BASE}/{endpoint}", cap=cap))


def current_identity(ctx):
    repo = decode(gh("api", BASE))
    need(repo["id"] == REPO_ID and repo["owner"]["id"] == OWNER_ID
         and repo["full_name"] == REPO and repo["private"] is False
         and repo["fork"] is False and repo["default_branch"] == "main", "Publisher identity changed")
    main = api("git/ref/heads/main")
    need(main["ref"] == "refs/heads/main" and main["object"]["type"] == "commit"
         and main["object"]["sha"] == ctx["commit"], "Main changed after build")
    t = api(f"git/ref/tags/{ctx['tag']}")
    need(t["ref"] == "refs/tags/" + ctx["tag"] and t["object"]["type"] == "commit"
         and t["object"]["sha"] == ctx["commit"], "Exact release tag changed")


def verify_installed_evidence(doc, ctx):
    """Independently match signed independent-Windows receipt to this invocation."""
    p = doc["proof"]
    j = api(f"actions/jobs/{p['attestation_job']}")
    a = api(f"actions/artifacts/{p['attestation_artifact']}")
    w = a["workflow_run"]
    need(j["id"] == p["attestation_job"] and j["run_id"] == ctx["run"]
         and j["run_attempt"] == ctx["attempt"] and j["head_sha"] == ctx["commit"]
         and j["conclusion"] == "success" and "windows-2025" in j["labels"]
         and (j["name"] == "independently-installed" or j["name"].endswith(" / independently-installed"))
         and a["id"] == p["attestation_artifact"] and a["expired"] is False
         and a["name"] == f"native-binding-independent-installed-proof-attempt-{ctx['attempt']}"
         and pos(a["size_in_bytes"]) and a["size_in_bytes"] <= 65536
         and a["digest"] == "sha256:" + p["attestation_sha256"]
         and w["id"] == ctx["run"] and w["head_sha"] == ctx["commit"]
         and w["repository_id"] == REPO_ID and w["head_repository_id"] == REPO_ID
         and w["head_branch"] == "main"
         and j["started_at"] <= a["created_at"] <= j["completed_at"], "Independent Windows evidence origin mismatch")
    raw = gh("api", f"{BASE}/actions/artifacts/{a['id']}/zip", cap=65536)
    need(len(raw) == a["size_in_bytes"] and sha(raw) == p["attestation_sha256"], "Independent evidence ZIP mismatch")
    file = "native.srez-native-binding-clean.json"
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        need(z.namelist() == [file] and 0 < z.getinfo(file).file_size <= 8192, "Wrong independent evidence ZIP")
        evidence = decode(z.read(file))
    need(evidence["schema"] == "native.binding-evidence.v1" and evidence["repository_id"] == REPO_ID
         and evidence["component"] == p["component"] and evidence["tag"] == p["tag"]
         and evidence["source_commit"] == p["commit"] and evidence["sdk_rev"] == doc["sdk_rev"]
         and evidence["bridge_rev"] == doc["bridge_rev"] and evidence["scenario"] == "binding-clean"
         and evidence["platform"] == "windows-x64" and evidence["packages"] == [{
            "family": "native-setup", "asset_name": p["asset"], "asset_bytes": p["asset_bytes"],
            "asset_sha256": p["asset_sha256"], "installed_exe": p["exe"], "installed_exe_bytes": p["exe_bytes"],
            "installed_exe_sha256": p["exe_sha256"], "arp_identity": p["arp"], "windows_run_id": ctx["run"]
         }], "Independent installed PE evidence mismatch")


def native_name(ctx):
    return f"Srez-Preview-Setup-{ctx['tag'][1:]}-x64.exe"


def stage_envelope(receipt):
    return {"schema": "native.binding-stage.v1", "repository_id": REPO_ID,
            "component": "native.srez", "receipt": receipt}


def canonical_stage(receipt):
    return (json.dumps(stage_envelope(receipt), sort_keys=True, separators=(",", ":")) + "\n").encode()


def check_native_stage_files(receipt, ctx, installer, sidecar):
    table = {a["name"]: a for a in receipt["assets"]}
    name = native_name(ctx)
    a, b = table[name], table[name + ".sha256"]
    need(0 < len(installer) <= MAX_NATIVE_INSTALLER and len(installer) == a["size"]
         and sha(installer) == a["digest"][7:] and installer[:2] == b"MZ",
         "Staged native setup bytes mismatch")
    need(0 < len(sidecar) <= 256 and len(sidecar) == b["size"] and sha(sidecar) == b["digest"][7:]
         and sidecar == (a["digest"][7:] + "  " + name + "\n").encode("ascii"),
         "Staged native setup checksum mismatch")


def write_stage_artifact(receipt, ctx, destination, source):
    validate_receipt(receipt, ctx)
    native = native_name(ctx)
    installer = (source / native).read_bytes()
    sidecar = (source / (native + ".sha256")).read_bytes()
    check_native_stage_files(receipt, ctx, installer, sidecar)
    raw = canonical_stage(receipt)
    need(0 < len(raw) <= MAX_STAGE_RECEIPT, "Stage receipt too large")
    destination.mkdir()
    for name, blob in [(STAGE, raw), (native, installer), (native + ".sha256", sidecar)]:
        with (destination / name).open("xb") as f:
            f.write(blob)


def validate_stage_archive(raw, receipt, ctx, receipt_sha):
    need(0 < len(raw) <= MAX_STAGE_ZIP, "Stage artifact archive exceeds bound")
    native = native_name(ctx)
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        need(sorted(z.namelist()) == sorted([STAGE, native, native + ".sha256"]),
             "Wrong stage artifact entries")
        contents = {}
        for file, cap in [(STAGE, MAX_STAGE_RECEIPT), (native, MAX_NATIVE_INSTALLER), (native + ".sha256", 256)]:
            info = z.getinfo(file)
            need(0 < info.file_size <= cap and not info.is_dir() and not info.flag_bits & 1,
                 "Invalid stage artifact entry")
            blob = z.read(info)
            need(len(blob) == info.file_size, "Stage entry size differs")
            contents[file] = blob
    envelope = contents[STAGE]
    need(sha(envelope) == receipt_sha and decode(envelope) == stage_envelope(receipt)
         and envelope == canonical_stage(receipt), "Stage receipt or schema differs")
    check_native_stage_files(receipt, ctx, contents[native], contents[native + ".sha256"])


def verify_stage_evidence(doc, receipt, ctx, artifact_id, artifact_digest):
    p = doc["proof"]
    need(p["stage_artifact"] == artifact_id and p["stage_sha256"] == artifact_digest,
         "Signer stage ID/digest differs from actual stage output")
    j = api(f"actions/jobs/{p['stage_job']}")
    a = api(f"actions/artifacts/{artifact_id}")
    w = a["workflow_run"]
    need(j["id"] == p["stage_job"] and j["run_id"] == ctx["run"]
         and j["run_attempt"] == ctx["attempt"] and j["head_sha"] == ctx["commit"]
         and j["name"] == "publish" and j["conclusion"] == "success"
         and a["id"] == artifact_id and a["name"] == f"native-binding-stage-attempt-{ctx['attempt']}"
         and a["expired"] is False and pos(a["size_in_bytes"]) and a["size_in_bytes"] <= MAX_STAGE_ZIP
         and a["digest"] == "sha256:" + artifact_digest
         and w["id"] == ctx["run"] and w["head_sha"] == ctx["commit"]
         and w["repository_id"] == REPO_ID and w["head_repository_id"] == REPO_ID
         and w["head_branch"] == "main" and j["started_at"] <= a["created_at"] <= j["completed_at"],
         "Stage producer or artifact identity mismatch")
    raw = gh("api", f"{BASE}/actions/artifacts/{artifact_id}/zip", cap=MAX_STAGE_ZIP)
    need(len(raw) == a["size_in_bytes"] and sha(raw) == artifact_digest, "Stage artifact ZIP digest mismatch")
    validate_stage_archive(raw, receipt, ctx, p["stage_receipt_sha256"])


def verify_draft_actual_bytes(receipt, ctx):
    """Privileged caller only: rehash all actual draft assets before promotion."""
    table = {a["name"]: a for a in receipt["assets"]}
    for name in names(ctx["tag"]):
        a = table[name]
        limit = 256 if name.endswith(".sha256") else 200 * 1024 * 1024
        need(pos(a["id"]) and 0 < a["size"] <= limit, "Actual draft asset size outside bound")
        raw = gh("api", "-H", "Accept: application/octet-stream", f"{BASE}/releases/assets/{a['id']}", cap=a["size"])
        need(len(raw) == a["size"] and sha(raw) == a["digest"][7:], "Actual draft asset bytes mismatch")
        if name.endswith(".sha256"):
            installer = name.removesuffix(".sha256")
            expected = (table[installer]["digest"][7:] + "  " + installer + "\n").encode("ascii")
            need(raw == expected, "Actual draft sidecar does not identify exact installer")


def get_draft(receipt, ctx, notes, additional=()):
    current_identity(ctx)
    return draft_check(api(f"releases/{receipt['release_id']}"), api("releases/latest"),
                       receipt, ctx, notes, additional)


def verify_uploaded(rows, data):
    for name, blob in data.items():
        a = next(a for a in rows if a["name"] == name)
        need(a["size"] == len(blob) and a["digest"] == "sha256:" + sha(blob), "Uploaded proof mismatch")


def upload_numeric(release_id, name, data):
    need(pos(release_id) and re.fullmatch(r"[A-Za-z0-9._-]+", name)
         and 0 < len(data) <= 200 * 1024 * 1024, "Invalid upload target")
    # Use exact official upload host and numeric draft ID; no mutable tag
    # lookup, no redirects forwarding credentials, no clobber or implicit retry.
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *args, **kwargs):
            return None
    endpoint = f"https://uploads.github.com/{BASE}/releases/{release_id}/assets?name={name}"
    req = urllib.request.Request(endpoint, data=data, method="POST", headers={
        "Authorization": "Bearer " + os.environ["GH_TOKEN"],
        "Content-Type": "application/octet-stream", "Accept": "application/vnd.github+json",
        "X-GitHub-Api-Version": "2022-11-28",
    })
    with urllib.request.build_opener(NoRedirect()).open(req, timeout=180) as response:
        need(response.status == 201 and response.geturl() == endpoint, "Unexpected upload response")
        raw = response.read(65537)
        need(len(raw) <= 65536, "Upload response too large")
    result = decode(raw)
    row = record_assets([result], [name])[0]
    need(row["size"] == len(data) and row["digest"] == "sha256:" + sha(data), "Uploaded asset identity mismatch")
    return row


def upload_proof_asset(release_id, name, path, data):
    need(name in (MANIFEST, BUNDLE) and pathlib.Path(path).read_bytes() == data, "Invalid proof upload target")
    return upload_numeric(release_id, name, data)


def upload_stage_asset(release_id, name):
    ctx = context()
    need(name in names(ctx["tag"]), "Unexpected stage installer or checksum")
    notes = (ROOT / "release-notes" / (ctx["tag"] + ".md")).read_text()
    current_identity(ctx)
    d = api(f"releases/{release_id}")
    release_ok(d, ctx, notes)
    need(d["id"] == release_id and name not in {a["name"] for a in d["assets"]}, "Wrong draft or conflicting asset")
    existing = record_assets(d["assets"], [a["name"] for a in d["assets"]])
    need(all(a["name"] in names(ctx["tag"]) for a in existing), "Unexpected draft assets")
    blob = pathlib.Path(name).read_bytes()
    row = upload_numeric(release_id, name, blob)
    current_identity(ctx)
    after = api(f"releases/{release_id}")
    release_ok(after, ctx, notes)
    need(after["id"] == release_id and record_assets(after["assets"], [a["name"] for a in existing] + [name])
         == sorted([*existing, row], key=lambda a: a["name"]), "Draft changed during numeric upload")


def promote_release(receipt, ctx, notes, rows):
    # GitHub has no transactional CAS across release metadata, assets and tag.
    # Re-check all exact identities just before and after the numeric-ID PATCH.
    # An authorized concurrent repository writer is outside this transaction's
    # threat boundary; such interference fails read-back, never retargets a tag.
    rid = receipt["release_id"]
    need(rows == get_draft(receipt, ctx, notes, (MANIFEST, BUNDLE)), "Draft changed before promotion")
    # Repeat actual all-six byte verification AFTER attaching authority and
    # immediately before the only publication write; never rely on metadata
    # alone across the attachment phase.
    verify_draft_actual_bytes(receipt, ctx)
    need(rows == get_draft(receipt, ctx, notes, (MANIFEST, BUNDLE)), "Draft changed during final byte readback")
    result = api(f"releases/{rid}", "--method", "PATCH", "-F", "draft=false", "-f", "make_latest=true")
    release_ok(result, ctx, notes, draft=False)
    need(result["id"] == rid and record_assets(result["assets"], names(ctx["tag"]) + [MANIFEST, BUNDLE]) == rows,
         "Promotion response release identity mismatch")
    current_identity(ctx)
    public = api(f"releases/{rid}")
    release_ok(public, ctx, notes, draft=False)
    need(public["id"] == rid and record_assets(public["assets"], names(ctx["tag"]) + [MANIFEST, BUNDLE]) == rows
         and api("releases/latest")["id"] == rid, "Published release identity mismatch")


def finalize():
    env = os.environ
    ctx = context()
    need(HEX40.fullmatch(SIGNER) and env["SIGNER_SHA"] == SIGNER, "SDK signer pin mismatch")
    receipt = decode(env["STAGED_RECEIPT"])
    validate_receipt(receipt, ctx)
    notes = (ROOT / "release-notes" / (ctx["tag"] + ".md")).read_text()
    ident(env["ATTESTATION_ID"])
    stage_id = ident(env["STAGE_ARTIFACT_ID"])
    stage_digest = env["STAGE_ARTIFACT_DIGEST"].removeprefix("sha256:")
    artifact = ident(env["SIGNED_ARTIFACT_ID"])
    digest = env["SIGNED_ARTIFACT_DIGEST"].removeprefix("sha256:")
    manifest_sha, bundle_sha = env["MANIFEST_SHA"], env["BUNDLE_SHA"]
    need(all(HEX64.fullmatch(x) for x in (digest, manifest_sha, bundle_sha, stage_digest)), "Invalid signer output digest")
    get_draft(receipt, ctx, notes)
    a = api(f"actions/artifacts/{artifact}")
    w = a["workflow_run"]
    need(a["id"] == artifact and a["name"] == f"native-binding-signed-manifest-attempt-{ctx['attempt']}" and a["expired"] is False
         and pos(a["size_in_bytes"]) and a["size_in_bytes"] <= MAX_ZIP and a["digest"] == "sha256:" + digest
         and w["id"] == ctx["run"] and w["repository_id"] == REPO_ID and w["head_repository_id"] == REPO_ID
         and w["head_sha"] == ctx["commit"] and w["head_branch"] == "main", "Wrong signed artifact identity")
    raw = gh("api", f"{BASE}/actions/artifacts/{artifact}/zip", cap=MAX_ZIP)
    need(len(raw) == a["size_in_bytes"] and sha(raw) == digest, "Signed artifact ZIP digest mismatch")
    data = signed_bytes(raw, manifest_sha, bundle_sha)
    doc = validate_manifest(data[MANIFEST], receipt, ctx)
    with tempfile.TemporaryDirectory() as work:
        paths = {name: pathlib.Path(work) / name for name in data}
        for name, blob in data.items():
            paths[name].write_bytes(blob)
        uri = f"https://github.com/native-rs/sdk/{WORKFLOW}@{SIGNER}"
        result = gh("attestation", "verify", str(paths[MANIFEST]), "--bundle", str(paths[BUNDLE]),
                    "--repo", REPO, "--cert-identity", uri, "--signer-digest", SIGNER,
                    "--source-ref", "refs/heads/main", "--source-digest", ctx["commit"],
                    "--cert-oidc-issuer", "https://token.actions.githubusercontent.com",
                    "--deny-self-hosted-runners", "--format", "json")
        verify_result(result, data[MANIFEST], ctx)
        verify_stage_evidence(doc, receipt, ctx, stage_id, stage_digest)
        verify_installed_evidence(doc, ctx)
        get_draft(receipt, ctx, notes)
        verify_draft_actual_bytes(receipt, ctx)
        get_draft(receipt, ctx, notes)
        added = []
        prior = receipt["assets"]
        for name in (MANIFEST, BUNDLE):
            row = upload_proof_asset(receipt["release_id"], name, paths[name], data[name])
            added.append(name)
            prior = sorted([*prior, row], key=lambda a: a["name"])
            need(prior == get_draft(receipt, ctx, notes, added), "Draft changed after proof upload")
        rows = prior
        verify_uploaded(rows, data)
        promote_release(receipt, ctx, notes, rows)
        print(f"Published verified Srez {ctx['tag']} release {receipt['release_id']} with signed native-setup manifest.")


def main():
    if len(sys.argv) == 6 and sys.argv[1] == "stage":
        draft, latest, assets = (decode(pathlib.Path(f).read_bytes()) for f in sys.argv[2:5])
        notes = pathlib.Path(sys.argv[5]).read_text()
        ctx = context()
        receipt = make_receipt(draft, latest, assets, ctx, notes)
        get_draft(receipt, ctx, notes)
        write_stage_artifact(receipt, ctx, ROOT / STAGE_DIR, pathlib.Path.cwd())
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as out:
            out.write("receipt=" + json.dumps(receipt, separators=(",", ":")) + "\n")
            out.write("draft_ready=true\n")
    elif len(sys.argv) == 4 and sys.argv[1] == "upload-stage":
        upload_stage_asset(ident(sys.argv[2]), sys.argv[3])
    elif sys.argv[1:] == ["finalize"]:
        finalize()
    else:
        raise SystemExit("stage <draft> <latest> <assets> <notes>, upload-stage <id> <name>, or finalize required")


if __name__ == "__main__":
    main()
