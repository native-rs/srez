"""Distinct test-only verifier. Never imports production authorization as a bypass."""
import io
import os
from pathlib import Path
import tempfile
import zipfile
import signed_release as s

REPO=s.REPO
BRANCH="refs/heads/ci/binding-handoff-rehearsal"
SHORT="ci/binding-handoff-rehearsal"
FLOW=f"{REPO}/.github/workflows/binding-handoff-rehearsal.yml@{BRANCH}"
PIN="57cab52fb99c7e159f3c016d4abea1f212c377d5"
WORKFLOW=".github/workflows/binding-handoff-rehearsal.yml"
SUBJECT="native.binding-handoff-canary.v1.json"
BUNDLE="native.binding-handoff-canary.v1.sigstore.json"
LEDGER="native-binding-stage-rehearsal-ledger.json"
OLD="8d729fb57f51d2cf41451f97a627f61881c516bb"
DRAFT=495741738
LATEST=494670903
TAG="v0.1.29"
SETUP="Srez-Preview-Setup-0.1.29-x64.exe"
SETUP_SHA="ecf0b7d1adbf3f190e4707d4980c69fae7692dc92a333690a1dd86f47040d98a"
PE_SHA="3ea546cc017418a23c23bd37eb12fc8ad055b68131e5b7c2470ee90c18218079"
SDK_REV="67d01a2783b73f288c7a04e0262c3ce936ded147"
BRIDGE_REV="80cc2c43728a94cc52830760ac437de21b75ff17"


def artifact(aid, digest, name, ctx, cap, job_id=None, job_name=None):
    a=s.api(f"actions/artifacts/{aid}"); w=a["workflow_run"]
    s.need(a["id"]==aid and a["name"]==name and a["expired"] is False
           and s.pos(a["size_in_bytes"]) and a["size_in_bytes"]<=cap and a["digest"]=="sha256:"+digest
           and w["id"]==ctx["run"] and w["head_sha"]==ctx["commit"] and w["repository_id"]==s.REPO_ID
           and w["head_repository_id"]==s.REPO_ID and w["head_branch"]==SHORT,"Wrong test artifact identity")
    if job_id is not None:
        j=s.api(f"actions/jobs/{job_id}")
        s.need(j["id"]==job_id and j["name"]==job_name and j["conclusion"]=="success"
               and j["run_id"]==ctx["run"] and j["run_attempt"]==ctx["attempt"]
               and j["head_sha"]==ctx["commit"] and j["started_at"]<=a["created_at"]<=j["completed_at"],
               "Wrong test producer job")
    raw=s.gh("api",f"{s.BASE}/actions/artifacts/{aid}/zip",cap=cap)
    s.need(len(raw)==a["size_in_bytes"] and s.sha(raw)==digest,"Test ZIP digest differs")
    return raw


def zip_entries(raw, expected):
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        s.need(sorted(z.namelist())==sorted(expected),"Unexpected test ZIP entries")
        out={}
        for name,cap in expected.items():
            i=z.getinfo(name)
            s.need(0<i.file_size<=cap and not i.is_dir() and not i.flag_bits&1,"Malformed test ZIP entry")
            blob=z.read(i);s.need(len(blob)==i.file_size,"Wrong test ZIP entry size")
            out[name]=blob
        return out


def verify_certificate(result, raw, ctx):
    obj=s.decode(result)
    s.need(type(obj) is list and len(obj)==1,"Ambiguous test certificate")
    v=obj[0]["verificationResult"];c=v["signature"]["certificate"]
    uri=f"https://github.com/native-rs/sdk/{WORKFLOW}@{PIN}"
    expected={"subjectAlternativeName":uri,"buildSignerURI":uri,"buildSignerDigest":PIN,
              "issuer":"https://token.actions.githubusercontent.com","runnerEnvironment":"github-hosted",
              "sourceRepositoryURI":f"https://github.com/{REPO}","sourceRepositoryDigest":ctx["commit"],
              "sourceRepositoryRef":BRANCH,"sourceRepositoryIdentifier":str(s.REPO_ID),
              "sourceRepositoryOwnerURI":"https://github.com/native-rs","sourceRepositoryOwnerIdentifier":str(s.OWNER_ID),
              "sourceRepositoryVisibilityAtSigning":"public","buildConfigURI":"https://github.com/"+FLOW,
              "buildConfigDigest":ctx["commit"],"buildTrigger":"push",
              "runInvocationURI":f"https://github.com/{REPO}/actions/runs/{ctx['run']}/attempts/{ctx['attempt']}"}
    s.need(all(c.get(k)==val for k,val in expected.items()),"Wrong nonauthority certificate identity")
    st=v["statement"]
    s.need(st["_type"]=="https://in-toto.io/Statement/v1" and st["predicateType"]=="https://slsa.dev/provenance/v1"
           and st["subject"]==[{"name":SUBJECT,"digest":{"sha256":s.sha(raw)}}],"Wrong nonauthority subject")
    s.need(any(t["type"]=="Tlog" and t["uri"] in ("https://rekor.sigstore.dev","https://log2025-1.rekor.sigstore.dev")
               for t in v["verifiedTimestamps"]),"Missing verified public timestamp")


def main():
    e=os.environ
    s.need(e.get("GITHUB_REPOSITORY")==REPO and e.get("GITHUB_REPOSITORY_ID")==str(s.REPO_ID)
           and e.get("GITHUB_REPOSITORY_OWNER_ID")==str(s.OWNER_ID) and e.get("GITHUB_REF")==BRANCH
           and e.get("GITHUB_WORKFLOW_REF")==FLOW and e.get("GITHUB_EVENT_NAME")=="push"
           and e.get("RUNNER_ENVIRONMENT")=="github-hosted" and not e.get("ACTIONS_ID_TOKEN_REQUEST_TOKEN")
           and s.HEX40.fullmatch(e["GITHUB_SHA"]) and e["GITHUB_SHA"]!=OLD and e["TEST_SIGNER_SHA"]==PIN,
           "Not the approved test-only verifier identity")
    ctx=dict(commit=e["GITHUB_SHA"],tag=TAG,run=s.ident(e["GITHUB_RUN_ID"]),attempt=s.ident(e["GITHUB_RUN_ATTEMPT"]))
    actual=dict(ctx,commit=OLD)
    s.ident(e["TEST_ATTESTATION_ID"])
    def digest(name):
        d=e[name].removeprefix("sha256:");s.need(s.HEX64.fullmatch(d),"Invalid test digest");return d
    stage_id=s.ident(e["STAGE_ARTIFACT_ID"]);stage_digest=digest("STAGE_ARTIFACT_DIGEST")
    ledger_id=s.ident(e["LEDGER_ARTIFACT_ID"]);ledger_digest=digest("LEDGER_ARTIFACT_DIGEST")
    signed_id=s.ident(e["TEST_SIGNED_ARTIFACT_ID"]);signed_digest=digest("TEST_SIGNED_ARTIFACT_DIGEST")
    sig_zip=artifact(signed_id,signed_digest,f"no-authority-handoff-signed-attempt-{ctx['attempt']}",ctx,s.MAX_ZIP)
    signed=zip_entries(sig_zip,{SUBJECT:s.MAX_MANIFEST,BUNDLE:s.MAX_BUNDLE})
    s.need(s.sha(signed[SUBJECT])==digest("TEST_MANIFEST_SHA") and s.sha(signed[BUNDLE])==digest("TEST_BUNDLE_SHA"),
           "Signed test files differ from returned hashes")
    doc=s.decode(signed[SUBJECT]);p=doc["proof"]
    s.need(set(doc)=={"schema","authority","original_draft_commit","read_only_draft_visible","sdk_rev","bridge_rev","proof"}
           and doc["schema"]=="native.binding-handoff-canary.v1" and doc["authority"] is False
           and doc["original_draft_commit"]==OLD and type(doc["read_only_draft_visible"]) is bool
           and doc["sdk_rev"]==SDK_REV and doc["bridge_rev"]==BRIDGE_REV
           and set(p)==s.PROOF_FIELDS-{"prerelease"},"Wrong nonauthority manifest schema")
    fixed=dict(component="native.srez",protocol="windows.snipping.sync.v1",repo=REPO,repo_id=s.REPO_ID,
               release_id=DRAFT,tag=TAG,commit=ctx["commit"],family="native-setup",
               arp="native.Srez.Preview_is1",publisher="native.",asset=SETUP,asset_bytes=16869679,
               asset_sha256=SETUP_SHA,exe="Srez.exe",exe_bytes=2585088,exe_sha256=PE_SHA,
               attestation_run=ctx["run"],attestation_attempt=ctx["attempt"],
               stage_artifact=stage_id,stage_sha256=stage_digest)
    s.need(all(type(p[k]) is type(v) and p[k]==v for k,v in fixed.items())
           and s.pos(p["stage_job"]) and s.pos(p["attestation_job"]) and s.pos(p["attestation_artifact"])
           and s.HEX64.fullmatch(p["stage_receipt_sha256"]) and s.HEX64.fullmatch(p["attestation_sha256"]),
           "Wrong nonauthority binding or independent evidence identity")
    ledger_raw=artifact(ledger_id,ledger_digest,f"native-binding-stage-rehearsal-ledger-attempt-{ctx['attempt']}",
                        ctx,65536,p["stage_job"],"publish")
    ledger=s.decode(zip_entries(ledger_raw,{LEDGER:32768})[LEDGER])
    s.need(set(ledger)=={"schema","old_draft_id","old_draft_tag","old_draft_commit","test_commit","run","attempt",
                         "previous_stable_id","previous_stable_tag","actual_assets","no_publication"}
           and ledger["schema"]=="native.binding-stage-rehearsal-nonauthority.v1"
           and ledger["old_draft_id"]==DRAFT and ledger["old_draft_tag"]==TAG and ledger["old_draft_commit"]==OLD
           and ledger["test_commit"]==ctx["commit"] and ledger["run"]==ctx["run"] and ledger["attempt"]==ctx["attempt"]
           and ledger["previous_stable_id"]==LATEST and ledger["previous_stable_tag"]=="v0.1.27"
           and ledger["no_publication"] is True,"Original draft ledger mismatch")
    receipt=dict(ctx,release_id=DRAFT,previous_id=LATEST,previous_tag="v0.1.27",assets=ledger["actual_assets"])
    s.validate_receipt(receipt,ctx)
    asset=next(a for a in receipt["assets"] if a["name"]==SETUP)
    s.need(asset["id"]==p["asset_id"] and asset["size"]==p["asset_bytes"] and asset["digest"]=="sha256:"+p["asset_sha256"],
           "Signed canary does not bind actual stage asset ID")
    stage=artifact(stage_id,stage_digest,f"native-binding-stage-attempt-{ctx['attempt']}",
                   ctx,s.MAX_STAGE_ZIP,p["stage_job"],"publish")
    s.validate_stage_archive(stage,receipt,ctx,p["stage_receipt_sha256"])
    proof_raw=artifact(p["attestation_artifact"],p["attestation_sha256"],
                       f"native-binding-independent-installed-proof-attempt-{ctx['attempt']}",
                       ctx,65536,p["attestation_job"],"handoff-canary / independently-installed")
    proof=s.decode(zip_entries(proof_raw,{"native.srez-native-binding-clean.json":8192})["native.srez-native-binding-clean.json"])
    s.need(proof["schema"]=="native.binding-evidence.v1" and proof["repository_id"]==s.REPO_ID
           and proof["component"]=="native.srez" and proof["tag"]==TAG and proof["source_commit"]==ctx["commit"]
           and proof["sdk_rev"]==SDK_REV and proof["bridge_rev"]==BRIDGE_REV and proof["scenario"]=="binding-clean"
           and proof["platform"]=="windows-x64" and proof["packages"]==[dict(family="native-setup",asset_name=SETUP,
             asset_bytes=p["asset_bytes"],asset_sha256=SETUP_SHA,installed_exe="Srez.exe",installed_exe_bytes=p["exe_bytes"],
             installed_exe_sha256=PE_SHA,arp_identity=p["arp"],windows_run_id=ctx["run"])],
           "Independent Windows canary proof differs")
    with tempfile.TemporaryDirectory() as work:
        paths={}
        for name,data in signed.items():
            pth=Path(work)/name;pth.write_bytes(data);paths[name]=pth
        uri=f"https://github.com/native-rs/sdk/{WORKFLOW}@{PIN}"
        verified=s.gh("attestation","verify",str(paths[SUBJECT]),"--bundle",str(paths[BUNDLE]),
                      "--repo",REPO,"--cert-identity",uri,"--signer-digest",PIN,"--source-ref",BRANCH,
                      "--source-digest",ctx["commit"],"--cert-oidc-issuer","https://token.actions.githubusercontent.com",
                      "--deny-self-hosted-runners","--format","json")
        verify_certificate(verified,signed[SUBJECT],ctx)
        # Production schema AND production certificate policy must reject this real signed test.
        try:
            s.validate_manifest(signed[SUBJECT],receipt,ctx)
        except ValueError: pass
        else: raise ValueError("Production accepted nonauthority test schema")
        try:
            s.verify_result(verified,signed[SUBJECT],ctx)
        except ValueError: pass
        else: raise ValueError("Production accepted nonauthority test certificate")
    # Actual old source is distinct from test source. GET-only finalizer re-read
    # of the old numeric draft and all six original asset bytes.
    actual_receipt=dict(receipt,commit=OLD)
    notes=(s.ROOT/"release-notes"/(TAG+".md")).read_text()
    before=s.get_draft(actual_receipt,actual,notes)
    s.verify_draft_actual_bytes(actual_receipt,actual)
    s.need(s.get_draft(actual_receipt,actual,notes)==before,"Old actual draft changed")
    print("Genuine nonauthority signature verified, production schema/certificate rejected; exact independent Windows proof, read-only visibility",doc["read_only_draft_visible"])
    print("Original draft and all six bytes reverified; no mutation/publication.")


if __name__=="__main__":
    main()
