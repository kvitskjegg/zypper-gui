import importlib.machinery
import importlib.util
import pathlib
import unittest
import os
import sys
import threading
import io
import xml.etree.ElementTree as ET
from unittest.mock import patch
from subprocess import CompletedProcess

path = pathlib.Path(__file__).resolve().parents[1] / 'packaging/zypper-gui-admin-session'
loader = importlib.machinery.SourceFileLoader('helper', str(path))
spec = importlib.util.spec_from_loader(loader.name, loader)
helper = importlib.util.module_from_spec(spec)
loader.exec_module(helper)

class KeyImportTests(unittest.TestCase):
    armor = "-----BEGIN PGP PUBLIC KEY BLOCK-----\n\nYWJj\n-----END PGP PUBLIC KEY BLOCK-----\n"
    fingerprint = "0C93DB12AED47A34C129979D87572EC9285BE872"
    listing = "pub:-:4096:1:285BE872:0:0::::scSC:\nfpr:::::::::0C93DB12AED47A34C129979D87572EC9285BE872:\nuid:::::::::Example publisher:"

    def test_bounded_public_key_only(self):
        helper.validate_key_request(self.armor, self.fingerprint)
        for bad in (self.armor * 2, self.armor.replace("PUBLIC", "PRIVATE"), "/etc/shadow", self.armor + "junk", "x" * (helper.MAX_KEY_BYTES + 1)):
            with self.assertRaises(ValueError):
                helper.validate_key_request(bad, self.fingerprint)
        with self.assertRaises(ValueError):
            helper.validate_key_request(self.armor, "285BE872")

    def test_reviewed_fingerprint_and_single_certificate(self):
        helper.check_key_listing(self.listing, self.fingerprint)
        for bad in (self.listing + "\n" + self.listing, self.listing.replace("pub:-", "pub:e"), self.listing.replace("pub:", "sec:"), "pub"):
            with self.assertRaises(ValueError):
                helper.check_key_listing(bad, self.fingerprint)
        with self.assertRaises(ValueError):
            helper.check_key_listing(self.listing, "A" * 40)

    def test_no_import_on_mismatch(self):
        from types import SimpleNamespace
        account = SimpleNamespace(pw_gid=1000, pw_name="tester", pw_dir="/home/tester")
        with patch.object(helper.pwd, "getpwuid", return_value=account), patch.object(helper.os, "getgrouplist", return_value=[1000]), patch.object(helper.subprocess, "run", return_value=CompletedProcess([], 0, self.listing.encode(), b"")) as run:
            with self.assertRaises(ValueError):
                helper.import_public_key(self.armor, "A" * 40, 1000)
            self.assertEqual(run.call_count, 1)
            self.assertEqual(run.call_args.kwargs["user"], 1000)
            self.assertEqual(run.call_args.kwargs["input"], self.armor.encode())

    def test_import_only_reviewed_bytes(self):
        from types import SimpleNamespace
        account = SimpleNamespace(pw_gid=1000, pw_name="tester", pw_dir="/home/tester")
        def run(args, **kwargs):
            if args[0] == "/usr/bin/gpg":
                self.assertEqual(kwargs["input"], self.armor.encode())
                self.assertEqual(kwargs["user"], 1000)
                return CompletedProcess(args, 0, self.listing.encode(), b"")
            self.assertEqual(args[:2], ["/usr/bin/rpmkeys", "--import"])
            path = pathlib.Path(args[2])
            self.assertEqual(path.read_bytes(), self.armor.encode())
            self.assertEqual(path.parent.stat().st_mode & 0o777, 0o700)
            return CompletedProcess(args, 0, b"", b"")
        with patch.object(helper.pwd, "getpwuid", return_value=account), patch.object(helper.os, "getgrouplist", return_value=[1000]), patch.object(helper.subprocess, "run", side_effect=run) as mock:
            self.assertEqual(helper.import_public_key(self.armor, self.fingerprint, 1000), (0, b"", b""))
            self.assertEqual(mock.call_count, 2)
            self.assertFalse(pathlib.Path(mock.call_args.args[0][2]).exists())

    def test_import_not_generic_command(self):
        with self.assertRaises(ValueError):
            helper.command(["import-public-key", self.armor, self.fingerprint])


class AdminTests(unittest.TestCase):
    def test_refresh_fixed_command(self):
        self.assertEqual(helper.command(['refresh']), ['/usr/bin/zypper', '--non-interactive', 'refresh'])
        for args in (['refresh', '--gpg-auto-import-keys'], ['refresh', '--no-gpg-checks'],
                     ['refresh', '--force'], ['refresh', 'Games'], ['admin', 'refresh'],
                     ['preview', 'refresh']):
            with self.assertRaises(ValueError):
                helper.command(args)

    def test_allowed(self):
        for args in (['addlock','--','plocate-gui'], ['removerepo','--','openSUSE:repo-oss'], ['modifyrepo','--enable','--','Games'], ['modifyrepo','--disable','--','Games'], ['modifyrepo','--priority','99','--','Games'], ['addrepo','--','https://example.org/repo/','Games']):
            self.assertEqual(helper.command(['admin', *args]), helper.BASE + args)
    def test_rejected(self):
        for args in (['install','--','foo'], ['dup'], ['addlock','--','*'], ['addlock','--','--help'], ['removerepo','--','1'], ['modifyrepo','--all','--','Games'], ['modifyrepo','--priority','0','--','Games'], ['addrepo','--','file:///etc/passwd','Games'], ['addrepo','--','https://user:password@example.org/','Games'], ['removelock','--','2']):
            with self.assertRaises(ValueError): helper.command(['admin', *args])
    def test_lock_snapshot(self):
        row = '2 | plocate-gui | package | (any) |'
        with patch.object(helper.subprocess,'run',return_value=CompletedProcess([],0,(row+'\n').encode(),b'')):
            self.assertEqual(helper.command(['admin','removelock','--','2',row]),helper.BASE+['removelock','--','2'])
            with self.assertRaises(ValueError): helper.command(['admin','removelock','--','2','2 | different | package | (any) |'])
            with self.assertRaises(ValueError): helper.command(['admin','removelock','--','1',row])
    def test_preview_preserved(self):
        with patch.object(helper, 'system_update_verb', return_value='dup'):
            self.assertIn('--dry-run',helper.command(['preview','dup']))
        self.assertEqual(helper.command(['history'])[-1],'/var/log/zypp/history')

class VariantTests(unittest.TestCase):
    def test_exact_variant_commands(self):
        target = 'snappergui|2.0.0~beta.1-2.1|x86_64|home:bjarte_k'
        repo = b'1 | home:bjarte_k | Linux Desktop Tools | Yes | Yes | Yes | 99 | 99 | rpm-md | https://example.invalid\n'
        with patch.object(helper.subprocess, 'run', return_value=CompletedProcess([],0,repo,b'')):
            for mode, flags in [('variant-install',[]), ('variant-upgrade',[]), ('variant-downgrade',['--oldpackage']), ('variant-reinstall',['--force'])]:
                args = ['install','--name','--from','home:bjarte_k',*flags,'--','snappergui.x86_64=2.0.0~beta.1-2.1']
                self.assertEqual(helper.transaction_command(['transaction',mode,target]), ['/usr/bin/zypper','--xmlout','--no-refresh',*args])
                self.assertEqual(helper.lab_command(['lab',mode,target]), ['/usr/bin/zypper','--xmlout','--no-refresh',args[0],'--dry-run',*args[1:]])
                self.assertEqual(helper.command(['preview-variant',mode,target]), helper.BASE+[args[0],'--dry-run',*args[1:]])
        self.assertEqual(helper.transaction_command(['transaction','variant-remove','foo|1:2-3|i586|']), ['/usr/bin/zypper','--xmlout','--no-refresh','remove','--name','--','foo.i586=1:2-3'])

    def test_reject_invalid_variants(self):
        for target in ('foo*|1-1|x86_64|repo', 'foo|1|x86_64|repo','foo|1-1|badarch|repo', 'foo|1-1|x86_64|https://repo', 'foo|1-1|x86_64|1', 'foo|1-1|x86_64|@System', 'foo|1-1|x86_64|--force', 'foo|1-1|x86_64|repo|--no-gpg-checks', 'foo|1-1|x86_64|repo\nextra', 'foo|1-1|x86_64|'):
            for prefix,builder in [('lab',helper.lab_command),('transaction',helper.transaction_command),('preview-variant',helper.command)]:
                with self.assertRaises(ValueError): builder([prefix,'variant-install',target])
        with self.assertRaises(ValueError): helper.variant_args('variant-remove','foo|1-1|x86_64|repo')

    def test_require_configured_unique_enabled_alias(self):
        target = 'foo|1-1|x86_64|repo'
        repo = b'1 | repo | Example | Yes | Yes | Yes | 99 | 99 | rpm-md | https://example.invalid\n'
        for data in (b'', repo.replace(b' | Yes |', b' | No |'), repo + repo.replace(b'1 | repo | Example', b'2 | other | repo')):
            with patch.object(helper.subprocess, 'run', return_value=CompletedProcess([],0,data,b'')):
                with self.assertRaises(ValueError): helper.transaction_command(['transaction','variant-install',target])

class PrivateLogTests(unittest.TestCase):
    def test_no_arbitrary_log_request(self):
        for parts in (['last-log', '/etc/shadow'], ['last-log', '../anything']):
            with self.assertRaises(ValueError): helper.command(parts)
        with self.assertRaises(ValueError): helper.read_session_log(None)

    @unittest.skipUnless(os.geteuid() == 0, 'requires root-owned log fixture')
    def test_private_bounded_log(self):
        import tempfile
        with tempfile.TemporaryDirectory() as d:
            path = pathlib.Path(d) / 'transaction.log'
            path.write_bytes(b'x' * (512 * 1024) + b'END')
            path.chmod(0o600)
            data = helper.read_session_log(path)
            self.assertTrue(data.startswith(b'[Showing last 512 KiB of log]'))
            self.assertTrue(data.endswith(b'END'))
            path.chmod(0o644)
            with self.assertRaises(ValueError): helper.read_session_log(path)
            path.chmod(0o600)
            link = pathlib.Path(d) / 'link'
            link.symlink_to(path)
            with self.assertRaises(OSError): helper.read_session_log(link)

class LabTests(unittest.TestCase):
    def test_only_fixed_dry_runs(self):
        for verb in ('dup','up','verify'):
            with patch.object(helper, 'system_update_verb', return_value=verb):
                self.assertEqual(helper.lab_command(['lab',verb]), ['/usr/bin/zypper','--xmlout','--no-refresh',verb,'--dry-run'])
        for parts in (['lab','install'], ['lab','verify','--force'], ['lab','dup','--auto-agree-with-licenses'], ['lab']):
            with self.assertRaises(ValueError): helper.lab_command(parts)

    def test_package_labs(self):
        base = ['/usr/bin/zypper','--xmlout','--no-refresh']
        for mode, args in [('install',['install','--dry-run']), ('remove',['remove','--dry-run']), ('reinstall',['install','--dry-run','--force'])]:
            self.assertEqual(helper.lab_command(['lab',mode,'plocate-gui']),base+args+['--','plocate-gui'])
        self.assertEqual(helper.command(['preview','install','--force','--','plocate-gui']), ['/usr/bin/zypper','--non-interactive','install','--dry-run','--force','--','plocate-gui'])
        for target in ('--help','+foo','foo*','foo=1','https://example.org/a.rpm','foo\nbar','/tmp/a.rpm'):
            for mode in ('install','remove','reinstall'):
                with self.assertRaises(ValueError): helper.lab_command(['lab',mode,target])
        for parts in (['lab','install','foo','--force'], ['lab','rpm','https://example.org/a.rpm'], ['lab','reinstall','--force']):
            with self.assertRaises(ValueError): helper.lab_command(parts)
    def test_local_rpm_lab(self):
        import tempfile
        with tempfile.TemporaryDirectory() as d:
            target = str(pathlib.Path(d)/'test package.rpm')
            pathlib.Path(target).touch()
            self.assertEqual(helper.lab_command(['lab','rpm',target]),['/usr/bin/zypper','--xmlout','--no-refresh','install','--dry-run','--',target])
            link = str(pathlib.Path(d)/'link.rpm'); os.symlink(target,link)
            with self.assertRaises(ValueError): helper.lab_command(['lab','rpm',link])
            with self.assertRaises(ValueError): helper.lab_command(['lab','rpm',d+'/missing.rpm'])
    def test_prompt_answers(self):
        xml = '<prompt id="1"><option value="1"/><option value="2"/><option value="s"/><option value="r"/><option default="1" value="c"/><option value="d"/><option value="x"/></prompt>'
        self.assertEqual(helper.prompt_answers(ET.fromstring(xml)), {'1','2','s','r','c','d'})
        self.assertEqual(helper.prompt_answers(ET.fromstring('<prompt id="0"><option value="y"/><option value="n"/><option value="x"/></prompt>')), {'y','n'})
        for kind in ('10','11','13','14','15','16','17','18','24','999'):
            self.assertEqual(helper.prompt_answers(ET.fromstring(f'<prompt id="{kind}"><option value="y"/></prompt>')), set())

    def run_fixture(self, prompts, answers):
        # The fake process writes two prompts and checks the exact replies.
        code = "import sys, os, termios\nassert os.isatty(0) and os.isatty(1)\nassert os.umask(0o022) == 0o022\nassert os.tcgetpgrp(0) == os.getpgrp()\nassert not termios.tcgetattr(0)[3] & termios.ECHO\nprint('<stream>',flush=True)\n"
        for xml, answer in prompts:
            code += f"print({xml!r},flush=True)\nassert sys.stdin.readline().strip()=={answer!r}\n"
        code += "print('</stream>',flush=True)\n"
        r, w = os.pipe()
        output = io.BytesIO()
        results = []
        thread = threading.Thread(target=lambda: results.append(helper.interactive_lab([sys.executable,'-u','-c',code], input_fd=r, output=output)))
        thread.start()
        import time
        try:
            for index, answer in enumerate(answers):
                deadline = time.monotonic()+3
                while output.getvalue().count(b'</prompt>') <= index and time.monotonic()<deadline: time.sleep(.01)
                self.assertGreater(output.getvalue().count(b'</prompt>'), index)
                if answer is None: break
                os.write(w, answer.encode()+b'\n')
            if answers and answers[-1] is None:
                os.close(w); w = None
            thread.join(5)
            self.assertFalse(thread.is_alive())
            return results[0], output.getvalue()
        finally:
            if w is not None: os.close(w)
            thread.join(5); os.close(r)

    def test_multiple_questions_same_process(self):
        p = '<prompt id="1"><description>Missing &apos;libuuid&apos;</description><option value="1"/><option value="2"/></prompt>'
        q = '<prompt id="1"><description>Missing python313-cbor2</description><option value="1"/><option value="2"/></prompt>'
        rc, out = self.run_fixture([(p,'1'),(q,'2')], ['1','2'])
        self.assertEqual(rc,0); self.assertIn(b'LAB11\n',out); self.assertIn(b'</stream>',out); self.assertNotIn(b'\r\n1\r\n',out); self.assertNotIn(b'\r\n2\r\n',out)

    def test_wrong_answer_rejected(self):
        p = '<prompt id="1"><option value="1"/></prompt>'
        rc, out = self.run_fixture([(p,'1')], ['2'])
        self.assertEqual(rc,125); self.assertNotIn(b'</stream>',out)

    def test_license_rejected(self):
        p = '<prompt id="10"><option value="y"/></prompt>'
        rc, out = self.run_fixture([(p,'y')], ['y'])
        self.assertEqual(rc,125); self.assertNotIn(b'</stream>',out)

    def test_complete_license_allows_explicit_acceptance(self):
        message = "In order to install 'demo', you must agree to terms of the following license agreement:\n\nExample terms."
        xml = '<message type="info">' + message + '</message>\n<prompt id="10"><option value="y"/><option value="n"/></prompt>'
        rc, out = self.run_fixture([(xml,'y')], ['y'])
        self.assertEqual(rc,0); self.assertIn(b'Example terms.',out)
    def test_gpg_accept_rejected(self):
        p = '<prompt id="14"><option value="a"/></prompt>'
        rc, out = self.run_fixture([(p,'a')], ['a'])
        self.assertEqual(rc,125)
    def test_stop_reaps_child(self):
        p = '<prompt id="1"><option value="1"/></prompt>'
        rc, out = self.run_fixture([(p,'1')], ['STOP'])
        self.assertEqual(rc, helper.STOPPED)
        self.assertNotIn(b'</stream>', out)

    def test_finish_ack_and_late_stop(self):
        for request, expected in ((b'ACK\n', True), (b'STOP\nACK\n', True), (b'bad\n', False), (b'ACK\nQUIT\n', False)):
            r,w = os.pipe()
            try:
                os.write(w, request)
                out = io.BytesIO()
                self.assertEqual(helper.finish_lab(r,out),expected)
                self.assertEqual(out.getvalue(), b'RESUMED\n' if expected else b'')
            finally:
                os.close(r); os.close(w)

    def test_cancel_closes_child(self):
        p = '<prompt id="1"><option value="1"/></prompt>'
        rc, out = self.run_fixture([(p,'1')], [None])
        self.assertEqual(rc,125); self.assertNotIn(b'</stream>',out)

class SessionReuseTests(unittest.TestCase):
    def test_two_labs_then_ordinary_request(self):
        # Exercise the actual main protocol with fake commands, never real root/Zypper.
        import subprocess
        bootstrap = r"""
import runpy, os, sys
h = runpy.run_path(sys.argv[1])
g = h['main'].__globals__
g['os'].geteuid = lambda: 0
os.environ['PKEXEC_UID'] = '1000'
g['lab_command'] = lambda parts: [sys.executable, '-u', '-c', 'import os; assert os.umask(0o022)==0o022; print("<stream>\\n<message>END 99</message>\\n</stream>")']
original_lab = g['lab_command']
g['lab_command'] = lambda parts: [sys.executable, '-u', '-c', 'import time; print(\'<stream>\\n<prompt id="1"><option value="1"/></prompt>\',flush=True); time.sleep(60)'] if parts[-1]=='stop-fixture' else original_lab(parts)
g['BASE'][0] = sys.executable
g['command'] = lambda parts: ['/bin/sh', '-c', 'umask'] if parts == ['history'] else [sys.executable, '-c', 'import os; print(oct(os.umask(0o077)))']
sys.exit(h['main']())
"""
        proc = subprocess.Popen([sys.executable, '-c', bootstrap, str(path)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
        def send(*parts):
            proc.stdin.write((' '.join(p.encode().hex() for p in parts)+'\n').encode()); proc.stdin.flush()
        def exact(size):
            import select, time
            data = b''
            deadline = time.monotonic() + 5
            while len(data) < size:
                if not select.select([proc.stdout], [], [], max(0, deadline - time.monotonic()))[0]:
                    self.fail(f'Protocol timeout reading {size} bytes, got {data!r}')
                chunk = os.read(proc.stdout.fileno(), size - len(data))
                if not chunk:
                    self.fail(f'Unexpected EOF: {data!r}')
                data += chunk
            return data
        def line():
            data = b''
            while not data.endswith(b'\n'):
                data += exact(1)
                self.assertLess(len(data), 4096)
            return data
        try:
            self.assertEqual(line(), b'READY LAB11 2.0.0-rc.3\n')
            for request in (('lab','verify'), ('lab','dup'), ('lab','install','plocate-gui'), ('lab','rpm','/tmp/file with spaces.rpm')):
                send(*request); self.assertEqual(line(), b'LAB11\n')
                payload = b''
                while True:
                    header = line()
                    self.assertTrue(header)
                    if header.startswith(b'END '):
                        self.assertEqual(header,b'END 0\n'); break
                    kind, size = header.split(); self.assertEqual(kind,b'DATA')
                    payload += exact(int(size))
                self.assertIn(b'END 99',payload)
                self.assertIn(b'</stream>',payload)
                proc.stdin.write(b'ACK\n'); proc.stdin.flush(); self.assertEqual(line(), b'RESUMED\n')
            send('lab','install','stop-fixture'); self.assertEqual(line(), b'LAB11\n')
            header = line(); kind,size = header.split(); self.assertEqual(kind,b'DATA'); exact(int(size))
            proc.stdin.write(b'STOP\n'); proc.stdin.flush()
            while True:
                header = line(); self.assertTrue(header)
                if header.startswith(b'END '):
                    self.assertEqual(header,b'END -1000\n'); break
                kind,size = header.split(); self.assertEqual(kind,b'DATA'); exact(int(size))
            proc.stdin.write(b'ACK\n'); proc.stdin.flush(); self.assertEqual(line(), b'RESUMED\n')
            for request, expected in ((('preview','dup'), b'0o22\n'), (('history',), b'0077\n')):
                send(*request)
                rc, a, b = map(int,line().split()); self.assertEqual(rc,0)
                self.assertEqual(exact(a),expected); self.assertEqual(exact(b),b'')
            proc.stdin.write(b'QUIT\n'); proc.stdin.flush()
            self.assertEqual(proc.wait(timeout=3),0)
        finally:
            if proc.poll() is None: proc.kill(); proc.wait()
            proc.stdin.close(); proc.stdout.close(); proc.stderr.close()

class TransactionTests(unittest.TestCase):
    summary = '<install-summary><to-install><solvable name="demo" edition="1" arch="x86_64"/></to-install></install-summary>'
    confirm = '<prompt id="0"><option value="y"/><option value="n"/></prompt>'
    error = '<prompt id="7"><option value="a"/><option value="r"/><option value="i"/></prompt>'
    trust = '<prompt id="14"><option value="r"/><option value="t"/><option value="a"/></prompt>'

    def test_real_command_allowlist(self):
        for mode, args in [('install',['install']),('remove',['remove']),('reinstall',['install','--force'])]:
            self.assertEqual(helper.transaction_command(['transaction',mode,'demo']),['/usr/bin/zypper','--xmlout','--no-refresh',*args,'--','demo'])
        for args in (['transaction','dup','demo'], ['transaction','install','--force'], ['transaction','install','/tmp/demo.rpm'], ['transaction','install','demo','--no-gpg-checks']):
            with self.assertRaises(ValueError): helper.transaction_command(args)

    def test_real_verify_exact_command(self):
        self.assertEqual(helper.transaction_command(['transaction','verify']), ['/usr/bin/zypper','--xmlout','--no-refresh','verify'])
        for args in (['transaction','verify','demo'], ['transaction','verify','--force'], ['transaction','verify','--dry-run'], ['transaction','rpm','/tmp/demo.rpm'], ['transaction','dup','--force']):
            with self.assertRaises(ValueError): helper.transaction_command(args)

    def test_distribution_update_policy(self):
        for distro, verb in [('opensuse-tumbleweed','dup'),('opensuse-slowroll','dup'),('opensuse-leap','up'),('fedora',None),('',None)]:
            self.assertEqual(helper.update_verb(f'ID="{distro}"\n'), verb)
            with patch.object(helper, 'system_update_verb', return_value=verb):
                for candidate in ('dup','up','update'):
                    for mode, builder in [('transaction',helper.transaction_command),('lab',helper.lab_command),('preview',helper.command)]:
                        if candidate == verb:
                            cmd = builder([mode,candidate])
                            self.assertIn(candidate, cmd)
                            self.assertEqual('--dry-run' in cmd, mode != 'transaction')
                            self.assertNotIn('--allow-vendor-change', cmd)
                            self.assertNotIn('--auto-agree-with-licenses', cmd)
                        else:
                            with self.assertRaises(ValueError): builder([mode,candidate])
                for flag in ('--force','--allow-vendor-change','--auto-agree-with-licenses','--no-gpg-checks'):
                    with self.assertRaises(ValueError): helper.transaction_command(['transaction',verb or 'dup',flag])

    def test_error_and_trust_policy(self):
        for committed in (False,True):
            for kind in ('4','5','6','7','8','21'):
                node=ET.fromstring(self.error.replace('id="7"',f'id="{kind}"'))
                self.assertEqual(helper.transaction_answers(node,committed=committed),{'a','r'})
                self.assertEqual(helper.disconnect_answer(kind,{'a','r'}),'a')
            self.assertEqual(helper.transaction_answers(ET.fromstring(self.trust),committed=committed),{'r'})
            self.assertEqual(helper.disconnect_answer('14',{'r'}),'r')
            checksum=ET.fromstring('<prompt id="18"><option value="abcd"/><option value="discard"/></prompt>')
            self.assertEqual(helper.transaction_answers(checksum,committed=committed),{'discard'})
            self.assertEqual(helper.disconnect_answer('18',{'discard'}),'discard')
            for kind in ('11','13','15','16','17','24'):
                self.assertEqual(helper.transaction_answers(ET.fromstring(self.confirm.replace('id="0"',f'id="{kind}"')),committed=committed),{'n'})
            self.assertIsNone(helper.disconnect_answer('999',{'a','n'}))
        self.assertEqual(helper.transaction_answers(ET.fromstring(self.confirm),committed=True),{'n'})

    def fixture(self, events, actions, **kwargs):
        import tempfile, time
        code = "import sys,os,time\nassert os.isatty(0)\nassert os.umask(0o022)==0o022\nprint('<stream>',flush=True)\n"
        for xml, expected in events:
            code += f"print({xml!r},flush=True)\n"
            if expected is not None:
                code += f"assert sys.stdin.readline().strip()=={expected!r}\n"
        code += "print('</stream>',flush=True)\n"
        with tempfile.TemporaryDirectory() as d:
            r,w=os.pipe(); out=io.BytesIO(); results=[]
            thread=threading.Thread(target=lambda: results.append(helper.transaction_lab([sys.executable,'-u','-c',code],r,out,d,**kwargs)),daemon=True)
            thread.start()
            try:
                for index, answer in enumerate(actions):
                    deadline=time.monotonic()+5
                    while out.getvalue().count(b'</prompt>')<=index and time.monotonic()<deadline: time.sleep(.01)
                    self.assertGreater(out.getvalue().count(b'</prompt>'),index)
                    if answer is None: os.close(w); w=None; break
                    os.write(w,answer.encode()+b'\n')
                thread.join(5); self.assertFalse(thread.is_alive())
                log=next(pathlib.Path(d).glob('*.log'))
                self.assertEqual(log.stat().st_mode & 0o777,0o600)
                return results[0],log.read_text()
            finally:
                if w is not None: os.close(w)
                thread.join(3); os.close(r)

    def test_local_nokey_explicit_and_one_time(self):
        msg = 'demo-1-1.noarch (Plain RPM files cache): Signature verification failed [4-Signatures public key is not available]'
        error = '<message type="error">'+msg+'</message>'
        prompt = '<prompt id="4"><option value="a"/><option value="r"/><option value="i"/></prompt>'
        rc,log = self.fixture([(self.summary,None),(self.confirm,'y'),(error,None),(prompt,'i'),(error,None),(prompt,'a')],['y','i','i'],local_nokey=msg)
        self.assertEqual(rc,125)
        self.assertEqual(log.count('Explicit local RPM missing-key exception approved'),1)
        self.assertIn('negative reply a to prompt 4',log)

    def test_stop_before_approval(self):
        rc,log=self.fixture([(self.summary,None),(self.confirm,'y')],['STOP'])
        self.assertEqual(rc,helper.STOPPED); self.assertNotIn('FINAL APPROVAL RECEIVED',log)

    def test_no_plan_no_approval(self):
        rc,log=self.fixture([(self.confirm,'y')],['y'])
        self.assertEqual(rc,125); self.assertNotIn('FINAL APPROVAL RECEIVED',log)

    def test_solver_invalidates_old_plan(self):
        solver = '<prompt id="1"><option value="1"/></prompt>'
        rc, log = self.fixture([(self.summary,None),(solver,'1'),(self.confirm,'y')],['1','y'])
        self.assertEqual(rc,125); self.assertNotIn('FINAL APPROVAL RECEIVED',log)

    def test_new_plan_after_solver_allows_approval(self):
        solver = '<prompt id="1"><option value="1"/></prompt>'
        rc, log = self.fixture([(self.summary,None),(solver,'1'),(self.summary,None),(self.confirm,'y')],['1','y'])
        self.assertEqual(rc,0); self.assertIn('FINAL APPROVAL RECEIVED',log)

    def test_successful_approval(self):
        rc,log=self.fixture([(self.summary,None),(self.confirm,'y')],['y'])
        self.assertEqual(rc,0); self.assertIn('FINAL APPROVAL RECEIVED',log); self.assertIn('Exit status: 0',log)

    def test_disconnect_after_approval_drains(self):
        rc,log=self.fixture([(self.summary,None),(self.confirm,'y'),(self.error,'a')],['y',None])
        self.assertEqual(rc,125); self.assertIn('negative reply a to prompt 7',log); self.assertIn('Exit status: 0',log)

    def test_retry_and_abort_explicit(self):
        rc,log=self.fixture([(self.summary,None),(self.confirm,'y'),(self.error,'r'),(self.error,'a')],['y','r','a'])
        self.assertEqual(rc,0); self.assertIn('Exit status: 0',log)

    def test_late_stop_does_not_kill_transaction(self):
        rc,log=self.fixture([(self.summary,None),(self.confirm,'y'),(self.error,'r')],['y','STOP\nr'])
        self.assertEqual(rc,0); self.assertIn('Exit status: 0',log)

    def test_cancel_before_approval(self):
        rc,log=self.fixture([(self.summary,None),(self.confirm,'n')],['n'])
        self.assertEqual(rc,0); self.assertNotIn('FINAL APPROVAL RECEIVED',log)

    def test_ignore_blocked_after_approval(self):
        rc,log=self.fixture([(self.summary,None),(self.confirm,'y'),(self.error,'a')],['y','i'])
        self.assertEqual(rc,125); self.assertIn('negative reply a to prompt 7',log); self.assertIn('Exit status: 0',log)

    def test_trust_blocked_after_approval(self):
        rc,log=self.fixture([(self.summary,None),(self.confirm,'y'),(self.trust,'r')],['y','a'])
        self.assertEqual(rc,125); self.assertIn('negative reply r to prompt 14',log); self.assertIn('Exit status: 0',log)


class LocalRpmStagingTests(unittest.TestCase):
    def test_signature_policy(self):
        digests = 'Header SHA256 digest: OK\nPayload SHA256 digest: OK\n'
        sig = 'Header V4 EdDSA/SHA512 Signature, key ID bb6794d1: '
        for text, rc, expected in [
            (sig+'OK\n'+digests,0,'verified'),
            (sig+'NOKEY\n'+digests,1,'missing-key'),
            (digests,0,'unsigned'),
            (digests,1,'blocked'),
            (sig+'NOKEY\n'+digests+'Payload digest: NOT OK',1,'blocked'),
            (sig+'NOTTRUSTED\n'+digests,1,'blocked'),
            (sig+'BAD\n'+digests,1,'blocked'),
            (sig+'OK',0,'blocked'),
            (sig+'OK\n'+digests+'unknown error',0,'blocked'),
        ]:
            self.assertEqual(helper.local_signature_policy(text,rc,'/tmp/package.rpm'),expected)

    def test_exact_missing_key_exception(self):
        msg = 'demo-1-1.noarch (Plain RPM files cache): Signature verification failed [4-Signatures public key is not available]'
        prompt = ET.fromstring('<prompt id="4"><option value="a"/><option value="r"/><option value="i"/></prompt>')
        self.assertTrue(helper.local_signature_exception(prompt,msg,True,msg))
        self.assertFalse(helper.local_signature_exception(prompt,msg,False,msg))
        self.assertFalse(helper.local_signature_exception(prompt,msg,True,None))
        for altered in (msg.replace('demo','dependency'),msg.replace('Plain RPM files cache','repo-oss'),msg.replace('4-Signatures public key is not available','2-Bad signature'),msg+'\nOther error'):
            self.assertFalse(helper.local_signature_exception(prompt,altered,True,msg))
        prompt.set('id','7')
        self.assertFalse(helper.local_signature_exception(prompt,msg,True,msg))

    def test_invalid_target(self):
        for target in ('/tmp/a.rpm', 'https://example.org/a.rpm\n'+'a'*64, '/tmp/a.rpm\nwrong', '/tmp/a.rpm\n'+'a'*64):
            with self.assertRaises(ValueError):
                with helper.stage_local_rpm(target, 0): pass

    @unittest.skipUnless(os.geteuid() == 0, 'requires root to test dropping UID')
    def test_private_copy_digest_signature_and_cleanup(self):
        import tempfile, hashlib, pwd, subprocess
        uid = pwd.getpwnam('nobody').pw_uid
        original_run = subprocess.run
        with tempfile.TemporaryDirectory() as d:
            os.chmod(d,0o755)
            source = pathlib.Path(d)/'example.rpm'; source.write_bytes(b'fixture data'); os.chmod(source,0o644)
            expected = hashlib.sha256(source.read_bytes()).hexdigest()
            def fake_rpm(cmd, **kw):
                if cmd[0] != '/usr/bin/rpm': return original_run(cmd, **kw)
                return CompletedProcess(cmd,0,b'Header V4 RSA/SHA256 Signature, key ID 12345678: OK\nHeader SHA256 digest: OK\nPayload SHA256 digest: OK\n' if '-Kv' in cmd else b'demo\n0:1.0-1.noarch\n',b'')
            with patch.object(helper.subprocess,'run',side_effect=fake_rpm):
                with helper.stage_local_rpm(str(source)+'\n'+expected,uid,d) as (copy,digest,name,version,policy):
                    self.assertEqual(policy,'verified'); self.assertEqual(digest,expected); self.assertEqual(name,'demo'); self.assertEqual(version,'0:1.0-1.noarch')
                    self.assertEqual(os.stat(copy).st_mode & 0o777,0o400)
                    self.assertEqual(os.stat(os.path.dirname(copy)).st_mode & 0o777,0o700)
                    source.write_bytes(b'changed'); self.assertEqual(pathlib.Path(copy).read_bytes(),b'fixture data')
                self.assertFalse(os.path.exists(copy))
                with self.assertRaisesRegex(ValueError,'changed since inspection'):
                    with helper.stage_local_rpm(str(source)+'\n'+expected,uid,d): pass
                source.write_bytes(b'fixture data'); os.chmod(source,0o600)
                with self.assertRaisesRegex(ValueError,'desktop user'):
                    with helper.stage_local_rpm(str(source)+'\n'+expected,uid,d): pass
                os.chmod(source,0o644)
                link=pathlib.Path(d)/'link.rpm'; link.symlink_to(source)
                with self.assertRaisesRegex(ValueError,'desktop user'):
                    with helper.stage_local_rpm(str(link)+'\n'+expected,uid,d): pass
            self.assertEqual(sorted(x.name for x in pathlib.Path(d).iterdir()),['example.rpm','link.rpm'])

    def test_local_transaction_uses_only_staged_file(self):
        from contextlib import nullcontext
        output=io.BytesIO()
        with patch.object(helper,'stage_local_rpm',return_value=nullcontext(('/private/package.rpm','a'*64,'demo','0:1-1.noarch','verified'))), patch.object(helper,'transaction_lab',return_value=0) as trans, patch.object(helper.subprocess,'run',return_value=CompletedProcess([],0,b'0:1-1.noarch\n',b'')):
            self.assertEqual(helper.local_rpm_transaction('/original.rpm',1000,output),0)
            self.assertEqual(trans.call_args.args[0],['/usr/bin/zypper','--xmlout','--no-refresh','install','--','/private/package.rpm'])
            self.assertIn(b'CHECK Exact staged RPM version present',output.getvalue())

    def test_unverified_local_command_scope(self):
        from contextlib import nullcontext
        for policy in ('unsigned','missing-key'):
            with patch.object(helper,'stage_local_rpm',return_value=nullcontext(('/private/package.rpm','a'*64,'demo','0:1-1.noarch',policy))), patch.object(helper,'transaction_lab',return_value=1) as trans:
                self.assertEqual(helper.local_rpm_transaction('/original.rpm',1000,io.BytesIO()),1)
                self.assertEqual(trans.call_args.args[0],['/usr/bin/zypper','--xmlout','--no-refresh','install']+(['--allow-unsigned-rpm'] if policy=='unsigned' else [])+['--','/private/package.rpm'])
                self.assertIn('UNVERIFIED PUBLISHER',trans.call_args.kwargs['staged_info'])
                self.assertEqual(bool(trans.call_args.kwargs['local_nokey']),policy=='missing-key')


if __name__ == '__main__': unittest.main()
