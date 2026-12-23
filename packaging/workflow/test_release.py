# Copyright (C) 2026 Michael Lane
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

import hashlib, importlib.util, json, tempfile, unittest, zipfile
from pathlib import Path
from unittest.mock import patch
import ftplib
import subprocess
import windows_signing

spec=importlib.util.spec_from_file_location('release',Path(__file__).with_name('release.py'))
r=importlib.util.module_from_spec(spec);spec.loader.exec_module(r)

class FTP:
    def __init__(self):self.files={};self.dirs=set();self.events=[]
    def mkd(self,p):
        if p in self.dirs:raise ftplib.error_perm('550 exists')
        self.dirs.add(p)
    def rmd(self,p):self.dirs.remove(p)
    def pwd(self):return '/'
    def cwd(self,p):pass
    def quit(self):pass
    def delete(self,p):self.files.pop(p,None)
    def retrbinary(self,cmd,callback):
        p=cmd[5:]
        if p not in self.files:raise ftplib.error_perm('550 absent')
        callback(self.files[p])
    def storbinary(self,cmd,f,size):self.files[cmd[5:]]=f.read()
    def rename(self,a,b):self.files[b]=self.files.pop(a);self.events.append(b)

class WorkflowTests(unittest.TestCase):
    def setUp(self):
        self.private=tempfile.TemporaryDirectory();self.override=patch.object(r,'PRIVATE',Path(self.private.name));self.override.start()
    def tearDown(self):self.override.stop();self.private.cleanup()

    def test_relay_copies_only_planned_files_and_returns_receipt(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);plan_path=self.fixture(root);plan=json.loads(plan_path.read_text())
            (root/'do-not-copy-private.txt').write_text('fixture not for relay')
            import direct_transfer as transfer
            import io
            pc=root/'pc'
            worker=root/'worker'/plan['scope']
            def upload(cfg,scope):
                self.assertEqual(scope,plan['scope'])
                data=io.BytesIO()
                transfer.send(pc/scope,data)
                data.seek(0)
                transfer.receive(worker,data)
            def remote(*args):
                self.assertEqual(args,('worker','publish'))
                self.assertFalse((worker/'do-not-copy-private.txt').exists())
                staged=json.loads((worker/'publish-plan.json').read_text())
                self.assertEqual([e['path'] for e in staged['files']],[e['path'] for e in plan['files']])
                for e in staged['files']:self.assertEqual(r.digest(worker/e['local']),e['sha256'])
                (worker/'PUBLISHED.json').write_text(json.dumps(staged))
            def proof(cfg,scope,name):
                (pc/scope/name).write_bytes((worker/name).read_bytes())
            with patch.object(transfer,'root',return_value=pc),patch.object(transfer.r,'version',return_value=plan['version']),patch.object(transfer.r,'git',return_value=plan['commit']),patch.object(transfer,'align'),patch.object(transfer,'upload',side_effect=upload),patch.object(transfer,'request',return_value=['worker','publish']),patch.object(r,'run',side_effect=remote),patch.object(transfer,'receipt',side_effect=proof):
                r.relay_publish({},plan_path,plan)
            self.assertEqual(json.loads((root/'PUBLISHED.json').read_text())['commit'],plan['commit'])

    def test_credential_file_host_mismatch_never_connects(self):
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/'hosting.env';p.write_text('FTP_HOST=unrelated.invalid\nFTP_USER=fixture\nFTP_PASS=fixture\n');p.chmod(0o600)
            with patch.object(r,'open_secure_connection') as connection:
                with self.assertRaisesRegex(RuntimeError,'different host'):r.connect({'ftp_credentials_file':str(p),'ftp_host':'web12.webprojaggt.de'})
                connection.assert_not_called()
    def test_unreachable_server_never_asks_for_password(self):
        with patch.object(r,'read_config',return_value={}),patch.object(r.ftplib,'FTP_TLS') as factory,patch.object(r.getpass,'getpass') as password:
            factory.return_value.connect.side_effect=TimeoutError('timeout')
            with self.assertRaisesRegex(RuntimeError,'No username or password was sent'):r.configure()
            password.assert_not_called();factory.return_value.close.assert_called_once()
    def test_tls_failure_never_sends_login(self):
        with patch.object(r.ftplib,'FTP_TLS') as factory:
            factory.return_value.auth.side_effect=r.ssl.SSLError('certificate verification failed')
            with self.assertRaisesRegex(RuntimeError,'encrypted connection failed'):r.open_secure_connection('example.invalid')
            factory.return_value.login.assert_not_called();factory.return_value.close.assert_called_once()
    def test_bad_password_is_distinguished_from_network_timeout(self):
        with patch.object(r.ftplib,'FTP_TLS') as factory:
            ftp=factory.return_value;ftp.login.side_effect=ftplib.error_perm('530 Login failed')
            with self.assertRaisesRegex(RuntimeError,'rejected the login'):r.login_connection(ftp,'user','fixture-only','/')
            ftp.close.assert_called_once()
    def test_scope_rejects_cross_platform_and_traversal(self):
        self.assertTrue(r.permitted('helper/1/melli-mac-arm64-v1.zip','helper'))
        for path in ['helper/1/../../private','helper/stable.json','updates/stable.json','helper/1/anything.zip']:
            self.assertFalse(r.permitted(path,'helper'))
        self.assertTrue(r.permitted('mac/123/file.dmg','mac-arm64'))
        for p in ('updates/stable.json','platforms/windows.json','platforms/mac-x86_64.json','mac/../index.html','/mac/123/a','mac\\123\\a'):
            self.assertFalse(r.permitted(p,'mac-arm64'))
    def test_unix_feeds_have_isolated_scopes(self):
        for scope,prefix in [('windows-linux','updates/ml-linux-x64'),('mac-arm64','mac/updates/ml-arm64'),('mac-x86_64','mac/updates/ml-x86_64')]:
            self.assertTrue(r.permitted(prefix+'/stable.json',scope))
        self.assertTrue(r.permitted('mac/updates/ml-arm64/123/Contents/MacOS/ml-studio','mac-arm64'))
        self.assertFalse(r.permitted('mac/updates/ml-x86_64/stable.json','mac-arm64'))
        self.assertFalse(r.permitted('updates/linux-x64/stable.json','mac-arm64'))
        self.assertFalse(r.permitted('mac/updates/ml-arm64/123/Contents/../escape','mac-arm64'))

    def test_windows_publication_only_accepts_branded_update_files(self):
        for path in ('updates/windows-x64/stable.json', 'updates/windows-x64/123/ML Studio.exe',
                     'updates/windows-x64/123/ML Studio Source.zip', 'updates/windows-x64/123/signed.json'):
            self.assertTrue(r.permitted(path, 'windows-linux'), path)
        for path in ('updates/stable.json', 'updates/123/lemonstudio.exe',
                     'updates/windows-x64/123/lemonstudio.exe', 'updates/windows-x64/123/Lemon Studio Source.zip'):
            self.assertFalse(r.permitted(path, 'windows-linux'), path)

    def test_transition_files_are_scoped_to_one_release_and_platform(self):
        import legacy_update as transition
        for platform, root in transition.ROOTS.items():
            scope = platform if platform.startswith('mac-') else 'windows-linux'
            paths = [root+'/stable.json', *(f'{root}/{transition.BUILD}/{name}' for name in transition.names(platform))]
            for path in paths:
                self.assertTrue(r.permitted(path, scope, transition.BUILD), path)
                self.assertFalse(r.permitted(path, scope, transition.BUILD + 1), path)
                self.assertFalse(r.permitted(path, 'website', transition.BUILD), path)
            self.assertFalse(r.permitted(f'{root}/{transition.BUILD}/../private', scope, transition.BUILD))

    def test_feed_only_choice_applies_to_one_build(self):
        cfg = {'windows_signing': {'feed_only_build': 123}}
        self.assertIsNone(windows_signing.settings(cfg, 123))
        for version in (None, 122, 124):
            with self.assertRaises(RuntimeError):
                windows_signing.settings(cfg, version)

    def test_windows_signing_requires_a_configured_identity(self):
        with tempfile.TemporaryDirectory() as d:
            tool = Path(d) / 'signtool.exe'
            tool.touch()
            config = {'windows_signing': {'signtool': str(tool), 'timestamp_url': 'https://timestamp.invalid'}}
            with self.assertRaisesRegex(RuntimeError, 'code-signing certificate or an Artifact Signing profile'):
                windows_signing.settings(config)

    def test_windows_signing_requires_successful_timestamped_verification(self):
        signing = ('signtool.exe', 'https://timestamp.invalid', ['/sha1', 'A' * 40])
        with patch.object(windows_signing.subprocess, 'run') as run:
            run.side_effect = [None, subprocess.CalledProcessError(2, 'verify')]
            with self.assertRaises(subprocess.CalledProcessError):
                windows_signing.sign(signing, 'ML Studio.exe')
            self.assertEqual(run.call_args_list[0].args[0], [
                'signtool.exe', 'sign', '/fd', 'SHA256', '/tr', 'https://timestamp.invalid',
                '/td', 'SHA256', '/sha1', 'A' * 40, 'ML Studio.exe',
            ])
            run.assert_called_with(['signtool.exe', 'verify', '/pa', '/all', '/tw', 'ML Studio.exe'], check=True)

    def fixture(self,root):
        source=root/'source.zip'
        with zipfile.ZipFile(source,'w') as archive:archive.writestr('source.txt','corresponding source')
        dmg=root/'app.dmg';dmg.write_bytes(b'app')
        manifest=root/'mac-arm64.json';manifest.write_text(json.dumps({'version':123}))
        entries=[{'path':rel,'local':p.name,'sha256':r.digest(p)} for rel,p in [('platforms/mac-arm64.json',manifest),('mac/123/app.dmg',dmg),('mac/123/source.zip',source)]]
        plan=root/'publish-plan.json';plan.write_text(json.dumps({'scope':'mac-arm64','version':123,'commit':'fixture','files':entries}))
        return plan
    def test_preupload_resumes_with_verified_files_and_defers_feed(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            plan = self.fixture(root)
            ftp = FTP()
            fail_once = [True]
            def verify(rel, path):
                self.assertEqual(ftp.files[rel],path.read_bytes())
                if rel.endswith('source.zip') and fail_once:
                    fail_once.pop()
                    raise ConnectionError('interrupted after transfer')
                return '"verified-by-test"'
            from urllib.error import HTTPError
            with patch.object(r,'connect',return_value=ftp), patch.object(r,'read_config',return_value={}), patch.object(r,'shared_folder',return_value=root/'shared'), patch.object(r,'verify_remote',side_effect=verify), patch.object(r.urllib.request,'urlopen',side_effect=HTTPError('url',304,'Unchanged',{},None)) as reused:
                with self.assertRaises(ConnectionError):
                    r.publish(plan,immutable_only=True)
                self.assertFalse((root/'PUBLISHED.json').exists())
                r.publish(plan,immutable_only=True)
                self.assertTrue((root/'FILES-VERIFIED.json').exists())
                self.assertNotIn('platforms/mac-arm64.json',ftp.events)
                r.publish(plan)
                self.assertEqual(ftp.events.count('mac/123/app.dmg'),1)
                self.assertEqual(ftp.events[-1],'platforms/mac-arm64.json')
                self.assertGreaterEqual(reused.call_count,3)

    def test_artifacts_verified_before_manifest(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);plan=self.fixture(root);ftp=FTP();verified=[]
            def verify(rel,p):
                self.assertEqual(ftp.files[rel],p.read_bytes());verified.append(rel)
                if rel.startswith('platforms/'):self.assertEqual(len(verified),3)
            with patch.object(r,'connect',return_value=ftp),patch.object(r,'read_config',return_value={}),patch.object(r,'shared_folder',return_value=root/'shared'),patch.object(r,'verify_remote',side_effect=verify):r.publish(plan)
            self.assertEqual(ftp.events[-1],'platforms/mac-arm64.json');self.assertFalse(ftp.dirs & {'.publish-mac-arm64.lock'})
    def test_interrupted_own_upload_lock_can_resume(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);plan=self.fixture(root);ftp=FTP();lock='.publish-mac-arm64.lock';ftp.dirs.add(lock)
            r.PRIVATE.mkdir(exist_ok=True);(r.PRIVATE/'publisher-id.txt').write_text('this-computer')
            ftp.files[lock+'/owner.json']=json.dumps({'publisher':'this-computer','scope':'mac-arm64'}).encode()
            with patch.object(r,'connect',return_value=ftp),patch.object(r,'read_config',return_value={}),patch.object(r,'shared_folder',return_value=root/'shared'),patch.object(r,'verify_remote'):
                r.publish(plan)
            self.assertNotIn(lock,ftp.dirs);self.assertTrue((root/'PUBLISHED.json').exists())
    def test_other_computers_upload_lock_is_preserved(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);plan=self.fixture(root);ftp=FTP();lock='.publish-mac-arm64.lock';ftp.dirs.add(lock)
            ftp.files[lock+'/owner.json']=json.dumps({'publisher':'another-computer','scope':'mac-arm64'}).encode()
            with patch.object(r,'connect',return_value=ftp),patch.object(r,'read_config',return_value={}):
                with self.assertRaisesRegex(RuntimeError,'Another computer'):r.publish(plan)
            self.assertIn(lock,ftp.dirs);self.assertFalse(ftp.events)
    def test_changed_staging_rejected_before_connection(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);plan=self.fixture(root);(root/'app.dmg').write_bytes(b'changed')
            with patch.object(r,'connect') as connection:
                with self.assertRaises(RuntimeError):r.publish(plan)
                connection.assert_not_called()
    def test_published_artifact_collision_never_replaced(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);plan=self.fixture(root);ftp=FTP();ftp.files['mac/123/app.dmg']=b'prior release'
            with patch.object(r,'connect',return_value=ftp),patch.object(r,'read_config',return_value={}):
                with self.assertRaises(RuntimeError):r.publish(plan)
            self.assertEqual(ftp.files['mac/123/app.dmg'],b'prior release');self.assertNotIn('platforms/mac-arm64.json',ftp.files)
    def test_newer_manifest_cannot_be_downgraded(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);plan=self.fixture(root);ftp=FTP();ftp.files['platforms/mac-arm64.json']=b'{"version":124}'
            with patch.object(r,'connect',return_value=ftp),patch.object(r,'read_config',return_value={}),patch.object(r,'verify_remote'):
                with self.assertRaises(RuntimeError):r.publish(plan)
            self.assertEqual(ftp.files['platforms/mac-arm64.json'],b'{"version":124}')

if __name__=='__main__':unittest.main()
