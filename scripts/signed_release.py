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
import zipfile

REPO = "native-rs/srez"
REPO_ID = 1491166455
OWNER_ID = 367345899
BASE = f"repos/{REPO}"
MANIFEST = "native.binding-release.v1.json"
BUNDLE = "native.binding-release.v1.sigstore.json"
# This literal is set to the coordinated, reviewed immutable SDK workflow commit
# before the draft PR runs. Do not accept caller-controlled signer identities.
SIGNER = "3df3680e50e91c3f61827f2e55c6ead278f0f604"
WORKFLOW = ".github/workflows/release-binding-attest.yml"
HEX40 = re.compile(r"[0-9a-f]{40}\Z")
HEX64 = re.compile(r"[0-9a-f]{64}\Z")
TAG = re.compile(r"v(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\Z")
MAX_ZIP = 256 * 1024
MAX_MANIFEST = 32 * 1024
MAX_BUNDLE = 128 * 1024
ROOT = pathlib.Path(__file__).resolve().parents[1]
FIELDS = ("id", "name", "size", "digest", "state")
PROOF_FIELDS = {
    "component", "protocol", "repo", "repo_id", "release_id", "tag", "commit",
    "prerelease", "family", "arp", "publisher", "asset", "asset_id",
    "asset_bytes", "asset_sha256", "exe", "exe_bytes", "exe_sha256",
    "attestation_run", "attestation_attempt", "attestation_job",
    "attestation_artifact", "attestation_sha256",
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
    need(all(receipt[k] == v for k, v in ctx.items())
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
         and HEX64.fullmatch(p["attestation_sha256"]), "Wrong installer or installed evidence")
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
    need(any(x["type"] == "Tlog" and x["uri"] == "https://rekor.sigstore.dev"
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
         and repo["full_name"] == REPO and repo["private"] is False, "Publisher identity changed")
    need(api("commits/main")["sha"] == ctx["commit"], "Main changed after build")
    t = api(f"git/ref/tags/{ctx['tag']}")
    need(t["ref"] == "refs/tags/" + ctx["tag"] and t["object"]["type"] == "commit"
         and t["object"]["sha"] == ctx["commit"], "Exact release tag changed")


def get_draft(receipt, ctx, notes, additional=()):
    current_identity(ctx)
    return draft_check(api(f"releases/{receipt['release_id']}"), api("releases/latest"),
                       receipt, ctx, notes, additional)


def verify_uploaded(rows, data):
    for name, blob in data.items():
        a = next(a for a in rows if a["name"] == name)
        need(a["size"] == len(blob) and a["digest"] == "sha256:" + sha(blob), "Uploaded proof mismatch")


def finalize():
    env = os.environ
    ctx = context()
    need(HEX40.fullmatch(SIGNER) and env["SIGNER_SHA"] == SIGNER, "SDK signer pin mismatch")
    receipt = decode(env["STAGED_RECEIPT"])
    validate_receipt(receipt, ctx)
    notes = (ROOT / "release-notes" / (ctx["tag"] + ".md")).read_text()
    ident(env["ATTESTATION_ID"])
    artifact = ident(env["SIGNED_ARTIFACT_ID"])
    digest = env["SIGNED_ARTIFACT_DIGEST"].removeprefix("sha256:")
    manifest_sha, bundle_sha = env["MANIFEST_SHA"], env["BUNDLE_SHA"]
    need(all(HEX64.fullmatch(x) for x in (digest, manifest_sha, bundle_sha)), "Invalid signer output digest")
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
    validate_manifest(data[MANIFEST], receipt, ctx)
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
        get_draft(receipt, ctx, notes)
        gh("release", "upload", ctx["tag"], "--repo", REPO, *(str(paths[n]) for n in [MANIFEST, BUNDLE]))
        rows = get_draft(receipt, ctx, notes, data.keys())
        verify_uploaded(rows, data)
        # Re-read identity and all assets immediately before the only promotion.
        need(rows == get_draft(receipt, ctx, notes, data.keys()), "Draft changed before promotion")
        gh("release", "edit", ctx["tag"], "--repo", REPO, "--verify-tag", "--draft=false", "--latest")
        current_identity(ctx)
        public = api(f"releases/{receipt['release_id']}")
        release_ok(public, ctx, notes, draft=False)
        need(record_assets(public["assets"], names(ctx["tag"]) + list(data)) == rows
             and api("releases/latest")["id"] == receipt["release_id"], "Published release identity mismatch")
        print(f"Published verified Srez {ctx['tag']} release {receipt['release_id']} with signed native-setup manifest.")


def main():
    if len(sys.argv) == 6 and sys.argv[1] == "stage":
        draft, latest, assets = (decode(pathlib.Path(f).read_bytes()) for f in sys.argv[2:5])
        notes = pathlib.Path(sys.argv[5]).read_text()
        ctx = context()
        receipt = make_receipt(draft, latest, assets, ctx, notes)
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as out:
            out.write("receipt=" + json.dumps(receipt, separators=(",", ":")) + "\n")
            out.write("draft_ready=true\n")
    elif sys.argv[1:] == ["finalize"]:
        finalize()
    else:
        raise SystemExit("stage <draft> <latest> <assets> <notes> or finalize required")


if __name__ == "__main__":
    main()
