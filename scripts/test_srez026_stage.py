import copy
import unittest
from unittest.mock import patch
import srez026_stage as s


class Gate(unittest.TestCase):
    def setUp(self):
        self.commit = "d" * 40
        self.rid, self.run = 73, 123
        self.notes = "release"
        self.data = {}
        for tag, rid, base, is_draft in [(s.PREVIOUS, s.BASE_ID, 100, False), (s.TAG, self.rid, 200, True)]:
            v = dict(id=rid, tag_name=tag, draft=is_draft, prerelease=False, body=self.notes)
            self.data[f"releases/{rid}"] = v
            self.data[f"releases/{rid}/assets?per_page=100"] = [
                dict(name=n, id=base+i, size=1+i, state="uploaded", digest="sha256:" + "%064x" % (base+i))
                for i,n in enumerate(s.names(tag))]
            self.data["git/ref/tags/" + tag] = dict(ref="refs/tags/"+tag, object=dict(type="commit", sha=s.BASE_SHA if not is_draft else self.commit))
        self.data["releases/latest"] = self.data[f"releases/{s.BASE_ID}"]
        self.data["commits/main"] = dict(sha=self.commit)
        self.enterContext(patch.object(s, "api", side_effect=lambda url: copy.deepcopy(self.data[url])))
        self.enterContext(patch.dict(s.os.environ, dict(GITHUB_REPOSITORY=s.REPO, GITHUB_REPOSITORY_ID=str(s.REPO_ID),
               GITHUB_REF="refs/heads/main", GITHUB_SHA=self.commit, GITHUB_EVENT_NAME="workflow_dispatch")))
        self.enterContext(patch.object(s.Path,"read_text",autospec=True,
                   side_effect=lambda p:"0.1.26" if p.name=="release-version" else self.notes))
        baseline=s.assets(self.data[f"releases/{s.BASE_ID}/assets?per_page=100"],s.PREVIOUS)
        self.enterContext(patch.object(s,"BASE_BUNDLE_SHA256",s.sha(s.canonical(baseline))))
        self.receipt=s.canonical(s.snapshot(self.rid, self.commit, self.run))
        self.enterContext(patch.object(s, "read_attestation", return_value=self.receipt))

    def guard(self, **kw):
        s.guard(self.run, self.rid, self.commit, s.sha(self.receipt), **kw)

    def test_exact_before_after(self):
        self.guard()
        target=self.data[f"releases/{self.rid}"]
        target["draft"]=False
        self.data["releases/latest"]=target
        self.guard(promoted=True)
        with self.assertRaises(ValueError):
            self.guard()

    def test_every_asset_identity_is_fixed(self):
        for rid in (s.BASE_ID,self.rid):
            rows=self.data[f"releases/{rid}/assets?per_page=100"]
            for row in rows:
                for key,new in [("id",999),("size",999),("digest","sha256:"+"e"*64),("name","unknown"),("state","new")]:
                    with self.subTest(rid=rid,name=row["name"],field=key), patch.dict(row,{key:new}):
                        with self.assertRaises(ValueError):
                            self.guard()

    def test_exact_set_tag_notes_commit_receipt(self):
        rows=self.data[f"releases/{self.rid}/assets?per_page=100"]
        rows.append(rows[0].copy())
        with self.assertRaises(ValueError):
            self.guard()
        rows.pop()
        for key, subkey,new in [("releases/latest","id",444),(f"releases/{self.rid}","prerelease",True),
                                 (f"releases/{self.rid}","body","other"),("commits/main","sha","1"*40)]:
            with patch.dict(self.data[key],{subkey:new}),self.assertRaises(ValueError):
                self.guard()
        with patch.dict(self.data["git/ref/tags/"+s.PREVIOUS]["object"],sha="2"*40),self.assertRaises(ValueError):
            self.guard()
        with self.assertRaises(ValueError):
            s.guard(self.run, self.rid, self.commit, "0"*64)


class Attestation(unittest.TestCase):
    def test_artifact_main_only_and_unchanged(self):
        import io, zipfile
        commit="e"*40
        buf=io.BytesIO()
        with zipfile.ZipFile(buf,"w") as z:
            z.writestr(s.RECEIPT,"receipt")
        blob=buf.getvalue()
        run=dict(id=183,repository={"id":s.REPO_ID},head_repository={"id":s.REPO_ID},path=".github/workflows/release.yml",
                 event="push",head_branch="main",head_sha=commit,status="completed",conclusion="success")
        artifact=dict(id=483,name=s.ARTIFACT,expired=False,size_in_bytes=len(blob),digest="sha256:"+s.sha(blob),
                      workflow_run=dict(id=183,repository_id=s.REPO_ID,head_repository_id=s.REPO_ID,
                                        head_branch="main",head_sha=commit))
        data={"actions/runs/183":run,"actions/runs/183/artifacts?name="+s.ARTIFACT+"&per_page=100":
              dict(total_count=1,artifacts=[artifact]),"actions/artifacts/483/zip":blob}
        with patch.object(s,"api",side_effect=lambda url,raw=False:data[url]):
            self.assertEqual(s.read_attestation(183,commit),b"receipt")
            for obj,k,v in [(run,"event","pull_request"),(run,"head_branch","pr"),(run,"conclusion","failure"),
                             (run,"path",".github/workflows/other.yml"),(artifact,"expired",True),(artifact,"digest",""),
                             (artifact["workflow_run"],"head_repository_id",7)]:
                with patch.dict(obj,{k:v}),self.assertRaises(ValueError):
                    s.read_attestation(183,commit)

if __name__ == "__main__":
    unittest.main()
