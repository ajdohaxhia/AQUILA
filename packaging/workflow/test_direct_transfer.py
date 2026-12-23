import io
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0,str(Path(__file__).parent))
import direct_transfer as t
import pipeline
import release as r
from checkpoints import atomic_json, digest, plan_files


class DirectTransfer(unittest.TestCase):
    def test_roundtrip_resume_corruption_and_receipt(self):
        with tempfile.TemporaryDirectory() as temp:
            pc = Path(temp)/'pc'/'website'
            worker = Path(temp)/'worker'/'website'
            page = pc/'objects'/'index.html'
            page.parent.mkdir(parents=True)
            page.write_bytes(b'local website fixture')
            h = digest(page)
            item = dict(path='index.html',sha256=h,local='objects/'+h+'/index.html')
            file = pc/item['local']
            file.parent.mkdir()
            page.rename(file)
            plan=dict(version=r.version(),scope='website',commit=r.git('rev-parse','HEAD'),files=[item])
            atomic_json(pc/'publish-plan.json',plan)
            stream=io.BytesIO()
            t.send(pc,stream)
            for _ in range(2):
                stream.seek(0)
                t.receive(worker,stream)
                self.assertEqual(digest(plan_files(worker/'publish-plan.json')[1]),h)
            target = worker/'publish-plan.json'
            target.write_bytes(target.read_bytes().replace(b'\r\n',b'\n'))
            self.assertEqual(t.plan_id(target),t.plan_id(pc/'publish-plan.json'))
            bad=stream.getvalue()[:-1]+b'x'
            for data in (bad,bad[:-1],bad.replace(h.encode(),b'0'*64,1)):
                with self.assertRaises(RuntimeError):
                    t.receive(worker,io.BytesIO(data))
                self.assertEqual(digest(worker/item['local']),h)
            with patch.object(t,'root',return_value=pc.parent),patch.object(t,'request',return_value=['local']),patch.object(t.subprocess,'check_output',return_value=json.dumps(plan).encode()) as read:
                t.receipt({},'website','PUBLISHED.json')
                self.assertEqual(json.loads((pc/'PUBLISHED.json').read_text()),plan)
                read.return_value=json.dumps(dict(plan,commit='old')).encode()
                with self.assertRaises(RuntimeError):
                    t.receipt({},'website','PUBLISHED.json')
            for bad in ['../bad', 'objects/'+h+'/../file','objects/'+h+'/..','objects/'+h+'/a:b']:
                with self.assertRaises(RuntimeError):
                    t.validate(dict(plan,files=[dict(item,local=bad)]),'website',plan['version'],plan['commit'])

    def test_worker_and_publisher_exchange(self):
        with patch.object(r,'read_config',return_value=dict(mac_repo='/mac repo',mac_python='python',publish_via_ssh='fixture')),patch.object(pipeline.b,'command'),patch.object(t,'align') as align,patch.object(t,'upload') as upload,patch.object(t,'download') as download,patch.object(t,'receipt') as proof:
            pipeline.remote(['probe'],'log',sync=True)
            align.assert_called_once()
            pipeline.remote(['worker','arm64'],'log')
            self.assertEqual(download.call_args.args[1],'mac-arm64')
            pipeline.remote(['publish-files-worker','windows-linux'],'log')
            self.assertEqual(upload.call_args.args[1],'windows-linux')
            self.assertEqual(proof.call_args.args[2],'FILES-VERIFIED.json')
            pipeline.remote(['publish-worker','mac-arm64'],'log')
            self.assertEqual(upload.call_count,1)
            self.assertEqual(proof.call_args.args[2],'PUBLISHED.json')

    def test_incremental_bundle_clean_only(self):
        shell=Path('C:/Program Files/Git/bin/bash.exe') if sys.platform=='win32' else Path('/bin/bash')
        if not shell.is_file():
            self.skipTest('Needs bash for local SSH simulation')
        with tempfile.TemporaryDirectory() as tmp:
            src=Path(tmp)/'PC repo'
            mac=Path(tmp)/'Mac repo'
            src.mkdir()
            def git(base,*args):
                return subprocess.check_output(['git','-C',str(base),'-c','user.name=Fixture','-c','user.email=fixture@localhost',*args],text=True).strip()
            git(src,'init','-q')
            (src/'song').write_text('v1')
            git(src,'add','song')
            git(src,'commit','-qm','v1')
            git(src,'clone','-q',str(src),str(mac))
            (src/'song').write_text('v2')
            git(src,'commit','-qam','v2')
            cfg={'mac_repo':mac.as_posix()}
            with patch.object(t,'ssh',side_effect=lambda cfg,cmd:[str(shell),'-c',cmd]),patch.object(r,'ROOT',src),patch.object(r,'git',side_effect=lambda *args:git(src,*args)):
                t.align(cfg)
                t.align(cfg)
                self.assertEqual(git(src,'rev-parse','HEAD'),git(mac,'rev-parse','HEAD'))
                (mac/'song').write_text('Mac work')
                with self.assertRaises(subprocess.CalledProcessError):
                    t.align(cfg)
                self.assertEqual((mac/'song').read_text(),'Mac work')
                git(mac,'commit','-qam','Mac work')
                with self.assertRaises(RuntimeError):
                    t.align(cfg)
