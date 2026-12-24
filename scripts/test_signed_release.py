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
                    attestation_run=100,attestation_attempt=2,attestation_job=1000,attestation_artifact=1001,attestation_sha256='3'*64)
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
        for key,value in [('repo_id',42),('component','native.clip'),('protocol','other'),('family','msi'),('commit','6'*40),('attestation_attempt',1),('asset_id',999),('asset_sha256','9'*64),('exe_bytes',0),('exe_sha256','yes'),('prerelease',True)]:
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
            for field in cert:
                old=cert[field];cert[field]='incorrect'
                with self.subTest(field=field),self.assertRaises(ValueError):run()
                cert[field]=old
            v['verifiedTimestamps']=[]
            with self.assertRaises(ValueError):run()

if __name__=='__main__':unittest.main()
