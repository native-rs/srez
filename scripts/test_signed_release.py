"""Network-free unit checks of the fail-closed stage/finalizer predicates."""
import copy
import io
import json
import unittest
import zipfile
from unittest.mock import patch
import signed_release as s

class Gates(unittest.TestCase):
    def setUp(self):
        self.ctx = dict(commit='a'*40, tag='v0.1.28', run=100, attempt=2)
        self.notes = "release notes"
        self.latest=dict(id=10, tag_name='v0.1.27', draft=False, prerelease=False)
        self.assets=[dict(id=i, name=n, size=8192, digest='sha256:'+'1'*64, state='uploaded')
                     for i,n in enumerate(s.names(self.ctx['tag']), 20)]
        self.release=dict(id=11,tag_name=self.ctx['tag'],target_commitish=self.ctx['commit'],
                          draft=True,prerelease=False,body=self.notes, assets=self.assets)
        self.receipt=s.make_receipt(self.release,self.latest,self.assets,self.ctx,self.notes)
        asset=next(a for a in self.assets if a['name']=='Srez-Preview-Setup-0.1.28-x64.exe')
        self.p=dict(component='native.srez', protocol='windows.snipping.sync.v1',repo=s.REPO,repo_id=s.REPO_ID,
                    release_id=11,tag=self.ctx['tag'],commit=self.ctx['commit'],prerelease=False,family='native-setup',
                    arp='native.Srez.Preview_is1',publisher='native.',asset=asset['name'],asset_id=asset['id'],
                    asset_bytes=asset['size'],asset_sha256=asset['digest'][7:],exe='Srez.exe',exe_bytes=1024,exe_sha256='2'*64,
                    attestation_run=100,attestation_attempt=2,attestation_job=1000,attestation_artifact=1001,attestation_sha256='3'*64,
                    stage_job=1002,stage_artifact=1003,stage_sha256='6'*64,stage_receipt_sha256='7'*64)
    def document(self):
        return json.dumps(dict(schema='native.binding-release.v1',sdk_rev='4'*40,bridge_rev='5'*40,proof=self.p)).encode()
    def test_receipt(self):
        s.validate_receipt(self.receipt,self.ctx)
        self.assertEqual(s.draft_check(self.release,self.latest,self.receipt,self.ctx,self.notes),self.assets)
        for key,value in [('release_id',10),('attempt',1),('commit','8'*40),('previous_tag','v0.1.29')]:
            invalid=dict(self.receipt,**{key:value})
            with self.assertRaises(ValueError):s.validate_receipt(invalid,self.ctx)
        for key,value in [('id',12),('target_commitish','main'),('draft',False),('prerelease',True)]:
            with self.assertRaises(ValueError):s.draft_check(dict(self.release,**{key:value}),self.latest,self.receipt,self.ctx,self.notes)
        with self.assertRaises(ValueError):s.make_receipt(self.release,dict(self.latest,tag_name='v0.1.29'),self.assets,self.ctx,self.notes)
        altered=copy.deepcopy(self.release)
        altered['assets'][0]['digest']='sha256:'+'0'*64
        with self.assertRaises(ValueError):s.draft_check(altered,self.latest,self.receipt,self.ctx,self.notes)
        with self.assertRaises(ValueError):s.record_assets(self.assets+[self.assets[0]],s.names(self.ctx['tag']))
    def test_manifest(self):
        self.assertEqual(s.validate_manifest(self.document(),self.receipt,self.ctx)['proof'],self.p)
        for key,value in [('repo_id',42),('component','native.clip'),('protocol','other'),('family','msi'),('commit','6'*40),('attestation_attempt',1),('stage_artifact',0),('stage_sha256','bad'),('asset_id',999),('asset_sha256','9'*64),('exe_bytes',0),('exe_sha256','yes'),('prerelease',True)]:
            old=self.p[key];self.p[key]=value
            with self.subTest(key=key),self.assertRaises(ValueError):s.validate_manifest(self.document(),self.receipt,self.ctx)
            self.p[key]=old
        with self.assertRaises(ValueError):s.decode(b'{"x":1,"x":2}')
    def test_bounded_zip(self):
        def archive(extra=False):
            b=io.BytesIO()
            with zipfile.ZipFile(b,'w') as z:
                z.writestr(s.MANIFEST,b'one')
                z.writestr(s.BUNDLE,b'two')
                if extra:z.writestr('third',b'extra')
            return b.getvalue()
        self.assertEqual(s.signed_bytes(archive(),s.sha(b'one'),s.sha(b'two')),{s.MANIFEST:b'one',s.BUNDLE:b'two'})
        for raw,first in [(archive(True),s.sha(b'one')),(archive(),s.sha(b'wrong'))]:
            with self.assertRaises(ValueError):s.signed_bytes(raw,first,s.sha(b'two'))
    def test_independent_installed_evidence(self):
        p=self.p
        evidence=dict(schema="native.binding-evidence.v1",repository_id=s.REPO_ID,component=p["component"],
                      tag=p["tag"],source_commit=p["commit"],sdk_rev="4"*40,bridge_rev="5"*40,
                      scenario="binding-clean",platform="windows-x64")
        evidence["packages"]=[dict(family="native-setup",asset_name=p["asset"],asset_bytes=p["asset_bytes"],
            asset_sha256=p["asset_sha256"],installed_exe=p["exe"],installed_exe_bytes=p["exe_bytes"],
            installed_exe_sha256=p["exe_sha256"],arp_identity=p["arp"],windows_run_id=self.ctx["run"])]
        buf=io.BytesIO()
        with zipfile.ZipFile(buf,"w") as z:
            z.writestr("native.srez-native-binding-clean.json",json.dumps(evidence))
        raw=buf.getvalue();p["attestation_sha256"]=s.sha(raw)
        doc=s.validate_manifest(self.document(),self.receipt,self.ctx)
        job=dict(id=p["attestation_job"],run_id=100,run_attempt=2,head_sha=p["commit"],conclusion="success",
                 labels=["windows-2025"],name="binding-manifest / independently-installed",
                 started_at="2026-01-01T00:00:00Z",completed_at="2026-01-01T00:10:00Z")
        a=dict(id=p["attestation_artifact"],expired=False,name="native-binding-independent-installed-proof-attempt-2",
               size_in_bytes=len(raw),digest="sha256:"+s.sha(raw),created_at="2026-01-01T00:05:00Z",
               workflow_run=dict(id=100,head_sha=p["commit"],repository_id=s.REPO_ID,head_repository_id=s.REPO_ID,
                                 head_branch="main"))
        with patch.object(s,"api",side_effect=lambda n:job if n.startswith("actions/jobs/") else a),patch.object(s,"gh",return_value=raw):
            s.verify_installed_evidence(doc,self.ctx)
            for key,invalid in [("run_attempt",1),("conclusion","failure"),("head_sha","9"*40),("name","unrelated")]:
                old=job[key];job[key]=invalid
                with self.subTest(key=key),self.assertRaises(ValueError):s.verify_installed_evidence(doc,self.ctx)
                job[key]=old
            for key,invalid in [("expired",True),("name","replayed"),("digest","sha256:"+"9"*64)]:
                old=a[key];a[key]=invalid
                with self.subTest(key=key),self.assertRaises(ValueError):s.verify_installed_evidence(doc,self.ctx)
                a[key]=old

    def stage_fixture(self):
        blobs={}
        for name in s.names(self.ctx["tag"]):
            if not name.endswith(".sha256"):
                blobs[name]=b"MZ"+name.encode()
                blobs[name+".sha256"]=(s.sha(blobs[name])+"  "+name+"\n").encode()
        assets=sorted([dict(id=i,name=n,size=len(data),digest="sha256:"+s.sha(data),state="uploaded")
                       for i,(n,data) in enumerate(blobs.items(),300)],key=lambda a:a["name"])
        receipt=s.make_receipt(dict(self.release,assets=assets),self.latest,assets,self.ctx,self.notes)
        return blobs,receipt

    def test_stage_artifact_archive_and_origin(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory
        blobs,receipt=self.stage_fixture()
        name=s.native_name(self.ctx)
        with TemporaryDirectory() as work:
            folder=Path(work)
            for n,data in blobs.items():(folder/n).write_bytes(data)
            destination=folder/"stage"
            s.write_stage_artifact(receipt,self.ctx,destination,folder)
            self.assertEqual(sorted(x.name for x in destination.iterdir()),sorted([s.STAGE,name,name+".sha256"]))
            staged={x.name:x.read_bytes() for x in destination.iterdir()}
        def archive(entries):
            b=io.BytesIO()
            with zipfile.ZipFile(b,"w") as z:
                for n,data in entries.items():z.writestr(n,data)
            return b.getvalue()
        raw=archive(staged)
        receipt_sha=s.sha(staged[s.STAGE])
        s.validate_stage_archive(raw,receipt,self.ctx,receipt_sha)
        for changed in [dict(staged,extra=b"no"),dict(staged,**{name:b"MZwrong"}),
                        dict(staged,**{name+".sha256":b"bad"}),dict(staged,**{s.STAGE:b'{"schema":"wrong"}'})]:
            with self.assertRaises(ValueError):s.validate_stage_archive(archive(changed),receipt,self.ctx,receipt_sha)
        p=dict(stage_job=2001,stage_artifact=2002,stage_sha256=s.sha(raw),stage_receipt_sha256=receipt_sha)
        j=dict(id=2001,run_id=100,run_attempt=2,head_sha=self.ctx["commit"],name="publish",conclusion="success",
               started_at="2026-01-01T00:00:00Z",completed_at="2026-01-01T00:01:00Z")
        a=dict(id=2002,name="native-binding-stage-attempt-2",expired=False,size_in_bytes=len(raw),
               digest="sha256:"+s.sha(raw),created_at="2026-01-01T00:00:30Z",
               workflow_run=dict(id=100,head_sha=self.ctx["commit"],repository_id=s.REPO_ID,
                                 head_repository_id=s.REPO_ID,head_branch="main"))
        with patch.object(s,"api",side_effect=lambda n:j if n.startswith("actions/jobs/") else a),patch.object(s,"gh",return_value=raw) as gh:
            s.verify_stage_evidence(dict(proof=p),receipt,self.ctx,2002,s.sha(raw))
            self.assertEqual(gh.call_args.args,("api",f"{s.BASE}/actions/artifacts/2002/zip"))
            for key,invalid in [("run_attempt",1),("conclusion","failure"),("name","unrelated")]:
                old=j[key];j[key]=invalid
                with self.assertRaises(ValueError):s.verify_stage_evidence(dict(proof=p),receipt,self.ctx,2002,s.sha(raw))
                j[key]=old
            for key,invalid in [("expired",True),("created_at","2026-01-01T00:02:00Z"),("digest","sha256:"+"9"*64)]:
                old=a[key];a[key]=invalid
                with self.assertRaises(ValueError):s.verify_stage_evidence(dict(proof=p),receipt,self.ctx,2002,s.sha(raw))
                a[key]=old
            with self.assertRaises(ValueError):s.verify_stage_evidence(dict(proof=p),receipt,self.ctx,999,s.sha(raw))

    def test_privileged_actual_draft_bytes(self):
        blobs,receipt=self.stage_fixture()
        ids={str(a["id"]):a["name"] for a in receipt["assets"]}
        def download(*args,**kwargs):
            self.assertEqual(args[:3],("api","-H","Accept: application/octet-stream"))
            return blobs[ids[args[3].rsplit("/",1)[1]]]
        with patch.object(s,"gh",side_effect=download) as gh:
            s.verify_draft_actual_bytes(receipt,self.ctx)
            self.assertEqual(gh.call_count,6)
            name=s.native_name(self.ctx)+".sha256"
            blobs[name]=b"wrong"
            with self.assertRaises(ValueError):s.verify_draft_actual_bytes(receipt,self.ctx)
        blobs,receipt=self.stage_fixture()
        name=s.native_name(self.ctx)+".sha256"
        blobs[name]=b"a"*len(blobs[name])
        for a in receipt["assets"]:
            if a["name"]==name:a["digest"]="sha256:"+s.sha(blobs[name])
        with patch.object(s,"gh",side_effect=download):
            with self.assertRaisesRegex(ValueError,"sidecar"):s.verify_draft_actual_bytes(receipt,self.ctx)

    def test_exact_ref_identity(self):
        repo=dict(id=s.REPO_ID,owner=dict(id=s.OWNER_ID),full_name=s.REPO,private=False,fork=False,default_branch="main")
        head=dict(ref="refs/heads/main",object=dict(type="commit",sha=self.ctx["commit"]))
        tag=dict(ref="refs/tags/v0.1.28",object=dict(type="commit",sha=self.ctx["commit"]))
        with patch.object(s,"gh",return_value=json.dumps(repo).encode()),patch.object(s,"api",side_effect=lambda n:head if n=="git/ref/heads/main" else tag) as api:
            s.current_identity(self.ctx)
            self.assertEqual([x.args[0] for x in api.call_args_list],["git/ref/heads/main","git/ref/tags/v0.1.28"])
            for row in (head,tag):
                old=row["ref"];row["ref"]="refs/tags/main"
                with self.assertRaises(ValueError):s.current_identity(self.ctx)
                row["ref"]=old
                row["object"]["type"]="tag"
                with self.assertRaises(ValueError):s.current_identity(self.ctx)
                row["object"]["type"]="commit"
                row["object"]["sha"]="9"*40
                with self.assertRaises(ValueError):s.current_identity(self.ctx)
                row["object"]["sha"]=self.ctx["commit"]

    def test_numeric_id_upload_and_promotion(self):
        raw=b"manifest"
        metadata=dict(id=200,name=s.MANIFEST,size=len(raw),digest="sha256:"+s.sha(raw),state="uploaded")
        from unittest.mock import MagicMock
        endpoint="https://uploads.github.com/repos/native-rs/srez/releases/11/assets?name="+s.MANIFEST
        response=MagicMock()
        response.__enter__.return_value=response
        response.status=201
        response.geturl.return_value=endpoint
        response.read.return_value=json.dumps(metadata).encode()
        with patch.dict(s.os.environ,{"GH_TOKEN":"test-only"}),patch.object(s.urllib.request,"build_opener") as opener:
            opener.return_value.open.return_value=response
            self.assertEqual(s.upload_numeric(11,s.MANIFEST,raw),metadata)
            request=opener.return_value.open.call_args.args[0]
            self.assertEqual(request.full_url,endpoint)
            self.assertEqual(request.get_method(),"POST")
            self.assertEqual(request.data,raw)
            response.read.return_value=json.dumps(dict(metadata,digest="sha256:"+"9"*64)).encode()
            with self.assertRaises(ValueError):s.upload_numeric(11,s.MANIFEST,raw)
            response.geturl.return_value=endpoint.replace("/11/","/12/")
            with self.assertRaises(ValueError):s.upload_numeric(11,s.MANIFEST,raw)
        bundle=dict(id=201,name=s.BUNDLE,size=12,digest="sha256:"+"7"*64,state="uploaded")
        rows=sorted(self.assets+[metadata,bundle],key=lambda a:a["name"])
        replacement=dict(self.release,id=12,assets=rows)
        with patch.object(s,"current_identity"),patch.object(s,"api") as api:
            api.side_effect=lambda n,*args: replacement if n=="releases/11" else self.latest
            with self.assertRaisesRegex(ValueError,"Draft identity"):s.promote_release(self.receipt,self.ctx,self.notes,rows)
            self.assertTrue(all("PATCH" not in c.args for c in api.call_args_list))
        public=dict(self.release,draft=False,published_at="2026-01-01",assets=rows)
        with patch.object(s,"get_draft",return_value=rows),patch.object(s,"verify_draft_actual_bytes"),patch.object(s,"current_identity"),patch.object(s,"api") as api:
            api.side_effect=lambda n,*args: public
            s.promote_release(self.receipt,self.ctx,self.notes,rows)
            self.assertEqual(api.call_args_list[0].args,("releases/11","--method","PATCH","-F","draft=false","-f","make_latest=true"))
        with patch.object(s,"get_draft",return_value=rows),patch.object(s,"verify_draft_actual_bytes"),patch.object(s,"current_identity"),patch.object(s,"api",return_value=dict(public,id=12)):
            with self.assertRaisesRegex(ValueError,"Promotion response"):s.promote_release(self.receipt,self.ctx,self.notes,rows)

    def test_second_actual_byte_recheck_after_attachment_blocks_promotion(self):
        manifest=self.document(); bundle=b"synthetic bundle for control-flow test"
        buf=io.BytesIO()
        with zipfile.ZipFile(buf,"w") as z:
            z.writestr(s.MANIFEST,manifest);z.writestr(s.BUNDLE,bundle)
        raw=buf.getvalue(); digest=s.sha(raw)
        a=dict(id=42,name="native-binding-signed-manifest-attempt-2",expired=False,size_in_bytes=len(raw),
               digest="sha256:"+digest,workflow_run=dict(id=100,repository_id=s.REPO_ID,head_repository_id=s.REPO_ID,
                   head_sha=self.ctx["commit"],head_branch="main"))
        env=dict(SIGNER_SHA=s.SIGNER,STAGED_RECEIPT=json.dumps(self.receipt),ATTESTATION_ID="99",
                 SIGNED_ARTIFACT_ID="42",SIGNED_ARTIFACT_DIGEST=digest,MANIFEST_SHA=s.sha(manifest),BUNDLE_SHA=s.sha(bundle),
                 STAGE_ARTIFACT_ID="1003",STAGE_ARTIFACT_DIGEST="6"*64)
        events=[]; attached={}
        def draft(receipt,ctx,notes,additional=()):
            events.append(("draft",tuple(additional)))
            return sorted(self.assets+[attached[n] for n in additional],key=lambda x:x["name"])
        def attach(rid,name,path,data):
            self.assertEqual(rid,11)
            events.append(("attach",name))
            row=dict(id=600+len(attached),name=name,size=len(data),digest="sha256:"+s.sha(data),state="uploaded")
            attached[name]=row
            return row
        def bytes_check(receipt,ctx):
            events.append(("actual-bytes",len(attached)))
            if len(attached)==2:raise ValueError("Second actual byte mismatch")
        def gh(*args,**kwargs):
            if args[0]=="api":return raw
            if args[:2]==("attestation","verify"):return b"fixture verification result"
            self.fail(f"Unexpected mutation via gh: {args}")
        def api(endpoint,*args,**kwargs):
            if endpoint=="actions/artifacts/42":return a
            self.fail(f"Unexpected release PATCH/read: {endpoint} {args}")
        with patch.dict(s.os.environ,env),patch.object(s,"context",return_value=self.ctx),patch.object(s,"get_draft",side_effect=draft),patch.object(s,"api",side_effect=api),patch.object(s,"gh",side_effect=gh),patch.object(s,"verify_result"),patch.object(s,"verify_stage_evidence"),patch.object(s,"verify_installed_evidence"),patch.object(s,"upload_proof_asset",side_effect=attach),patch.object(s,"verify_draft_actual_bytes",side_effect=bytes_check):
            with self.assertRaisesRegex(ValueError,"Second actual byte mismatch"):s.finalize()
        self.assertEqual([x for x in events if x[0] in ("actual-bytes","attach")],
                         [("actual-bytes",0),("attach",s.MANIFEST),("attach",s.BUNDLE),("actual-bytes",2)])
        self.assertEqual(events[-2],("draft",(s.MANIFEST,s.BUNDLE)))

    def test_signature_rejected_before_upload_or_promotion(self):
        manifest=self.document(); bundle=b"fabricated; verification must fail"
        buf=io.BytesIO()
        with zipfile.ZipFile(buf,"w") as z:
            z.writestr(s.MANIFEST,manifest);z.writestr(s.BUNDLE,bundle)
        raw=buf.getvalue(); digest=s.sha(raw)
        a=dict(id=42,name="native-binding-signed-manifest-attempt-2",expired=False,size_in_bytes=len(raw),
               digest="sha256:"+digest,workflow_run=dict(id=100,repository_id=s.REPO_ID,head_repository_id=s.REPO_ID,
                   head_sha=self.ctx["commit"],head_branch="main"))
        env=dict(SIGNER_SHA=s.SIGNER,STAGED_RECEIPT=json.dumps(self.receipt),ATTESTATION_ID="99",
                 SIGNED_ARTIFACT_ID="42",SIGNED_ARTIFACT_DIGEST=digest,MANIFEST_SHA=s.sha(manifest),BUNDLE_SHA=s.sha(bundle),
                 STAGE_ARTIFACT_ID="1003",STAGE_ARTIFACT_DIGEST="6"*64)
        calls=[]
        def run(*args,**kwargs):
            calls.append(args)
            if args[0]=="api":return raw
            if args[:2]==("attestation","verify"):raise ValueError("Invalid attestation")
            self.fail(f"Unexpected mutation: {args}")
        with patch.dict(s.os.environ,env),patch.object(s,"context",return_value=self.ctx),patch.object(s,"get_draft"),patch.object(s,"api",return_value=a),patch.object(s,"gh",side_effect=run):
            with self.assertRaisesRegex(ValueError,"Invalid attestation"):s.finalize()
        self.assertEqual([x[0] for x in calls],["api","attestation"])

    def test_verified_certificate_claims(self):
        with patch.object(s,'SIGNER','c'*40):
            uri=f'https://github.com/native-rs/sdk/{s.WORKFLOW}@{s.SIGNER}'
            cert=dict(subjectAlternativeName=uri, buildSignerURI=uri, buildSignerDigest=s.SIGNER,
                      issuer='https://token.actions.githubusercontent.com',runnerEnvironment='github-hosted',
                      sourceRepositoryURI=f'https://github.com/{s.REPO}',sourceRepositoryDigest=self.ctx['commit'],
                      sourceRepositoryRef='refs/heads/main',sourceRepositoryIdentifier=str(s.REPO_ID),
                      sourceRepositoryOwnerURI='https://github.com/native-rs',sourceRepositoryOwnerIdentifier=str(s.OWNER_ID),
                      sourceRepositoryVisibilityAtSigning='public',buildConfigURI=f'https://github.com/{s.REPO}/.github/workflows/release.yml@refs/heads/main',
                      buildConfigDigest=self.ctx['commit'],buildTrigger='push',runInvocationURI=f'https://github.com/{s.REPO}/actions/runs/100/attempts/2')
            manifest=self.document()
            v=dict(signature=dict(certificate=cert),statement=dict(_type='https://in-toto.io/Statement/v1',
               predicateType='https://slsa.dev/provenance/v1',subject=[dict(name=s.MANIFEST,digest=dict(sha256=s.sha(manifest)))]),
               verifiedTimestamps=[dict(type='Tlog',uri='https://rekor.sigstore.dev')])
            def run():s.verify_result(json.dumps([dict(verificationResult=v)]).encode(),manifest,self.ctx)
            run()
            v['verifiedTimestamps']=[dict(type='Tlog',uri='https://log2025-1.rekor.sigstore.dev')]
            run()
            for field in cert:
                old=cert[field];cert[field]='incorrect'
                with self.subTest(field=field),self.assertRaises(ValueError):run()
                cert[field]=old
            v['verifiedTimestamps']=[]
            with self.assertRaises(ValueError):run()

if __name__=='__main__':unittest.main()
