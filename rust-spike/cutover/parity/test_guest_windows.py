"""Tests for the Windows guest driver. No Windows needed: commands are recorded, not run."""
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest_linux  # noqa: E402
import guest_windows as gw  # noqa: E402


class Recorder:
    def __init__(self):
        self.calls = []

    def __call__(self, *cmd, check=True, **kw):
        self.calls.append([str(c) for c in cmd])
        return mock.Mock(stdout='')


class SqlEncoding(unittest.TestCase):
    def test_utf8_manifest_text_survives_a_legacy_windows_locale(self):
        native_run = subprocess.run

        def emit_utf8(_command, **options):
            # A real child emits PostgreSQL UTF-8 bytes; emulate Windows' default
            # decoder when the adapter leaves its encoding unspecified.
            options.setdefault('encoding', 'cp1252')
            return native_run([sys.executable, '-c',
                               'import sys;sys.stdout.buffer.write(bytes.fromhex("e280990a"))'],
                              **options)

        with mock.patch.object(gw, 'db_port', return_value=1), \
                mock.patch.object(gw, 'psql_exe', return_value=Path('psql.exe')), \
                mock.patch.object(gw.subprocess, 'run', side_effect=emit_utf8):
            self.assertEqual(gw.psql('SELECT chr(8217)'), ['\u2019'])


class Inputs(unittest.TestCase):
    def test_finds_installer_and_fixture(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / 'Moss-7.0.0-setup.exe').write_text('x')
            (Path(d) / 'instance-fixture.exe').write_text('x')
            setup, fixture = gw.find_inputs(d)
            self.assertEqual((setup.name, fixture.name), ('Moss-7.0.0-setup.exe', 'instance-fixture.exe'))

    def test_missing_pieces_fail_plainly(self):
        with tempfile.TemporaryDirectory() as d:
            with self.assertRaises(SystemExit) as e:
                gw.find_inputs(d)
            self.assertIn('Moss-*-setup.exe', str(e.exception))
            (Path(d) / 'Moss-7.0.0-setup.exe').write_text('x')
            with self.assertRaises(SystemExit) as e:
                gw.find_inputs(d)
            self.assertIn('instance-fixture.exe', str(e.exception))


class Database(unittest.TestCase):
    def test_port_comes_from_run_state(self):
        with tempfile.TemporaryDirectory() as d:
            run = Path(d) / 'database/run'
            run.mkdir(parents=True)
            (run / 'state.json').write_text(json.dumps({'endpoint': {'socket_dir': None, 'port': 55432}}))
            self.assertEqual(gw.db_port(Path(d)), 55432)

    def test_open_admin_adds_trust_line_once(self):
        with tempfile.TemporaryDirectory() as d:
            db = Path(d) / 'database/db'
            db.mkdir(parents=True)
            (db / 'pg_hba.conf').write_text('host all all 127.0.0.1/32 scram-sha-256\n')
            rec = Recorder()
            with mock.patch.object(gw, 'FOLDER', Path(d)), mock.patch.object(gw, 'sh', rec), \
                    mock.patch.object(gw, 'program_dir', return_value=Path('P')):
                gw.open_admin()
                gw.open_admin()
            text = (db / 'pg_hba.conf').read_text()
            self.assertEqual(text.count(gw.HBA_LINE), 1)
            self.assertTrue(text.startswith(gw.HBA_LINE))
            self.assertEqual(len(rec.calls), 1)
            self.assertTrue(rec.calls[0][0].endswith('pg_ctl.exe'))
            self.assertEqual(rec.calls[0][1], 'reload')


class Agent(unittest.TestCase):
    def test_installs_cmd_shim_and_fixture_address(self):
        with tempfile.TemporaryDirectory() as d:
            src = Path(d) / 'standin_agent.py'
            src.write_text('print(1)')
            runner = Path(d) / 'runner'
            gw.install_agent(runner, 'owner-1', src, 'http://10.0.2.2:9')
            shim = (runner / 'programs/opencode.cmd').read_text()
            self.assertIn('standin_agent.py', shim)
            self.assertIn('%*', shim)
            self.assertTrue((runner / 'programs/standin_agent.py').is_file())
            cfg = json.loads((runner / 'accounts/owner-1/home/standin.json').read_text())
            self.assertEqual(cfg, {'url': 'http://10.0.2.2:9'})


class Setup(unittest.TestCase):
    def test_setup_order(self):
        with tempfile.TemporaryDirectory() as d:
            ins = Path(d) / 'in'
            ins.mkdir()
            (ins / 'Moss-7.0.0-setup.exe').write_text('x')
            (ins / 'instance-fixture.exe').write_text('x')
            rec = Recorder()
            local = Path(d) / 'local'
            folder = local / 'Moss/servers/default'
            prog = local / 'Programs/Moss/versions/7.0.0'
            overlay = Path(d) / 'overlay'
            overlay.mkdir()
            (overlay / 'moss-server.exe').write_text('GNU program marker')
            (overlay / 'moss-launcher.exe').write_text('GNU launcher marker')
            (overlay / 'moss-confine.exe').write_text('unsupported Linux helper')

            def fake(*cmd, **kw):
                rec(*cmd)
                if str(cmd[0]).endswith('instance-fixture.exe'):
                    self.assertEqual((prog / 'moss-server.exe').read_text(), 'GNU program marker')
                    self.assertEqual((prog.parents[1] / 'moss-launcher.exe').read_text(),
                                     'GNU launcher marker', 'the login service uses the root launcher')
                    self.assertFalse((prog / 'moss-confine.exe').exists(),
                                     'Windows staging excludes the unsupported confinement helper')
                if str(cmd[0]).endswith('moss-launcher.exe') and cmd[1] == 'service-start':
                    folder.mkdir(parents=True, exist_ok=True)
                    (folder / 'running.json').write_text('{}')
                return mock.Mock(stdout='a\nwords here\n')
            with mock.patch.object(gw, 'sh', fake), mock.patch.object(gw, 'FOLDER', folder), \
                    mock.patch.object(gw, 'HOME', Path(d)), mock.patch.object(gw, 'reset'), \
                    mock.patch.object(gw, 'program_dir', return_value=prog):
                gw.setup(mock.Mock(inputs=str(ins), overlay=str(overlay), share_ip=None, no_instance=False))
            names = [Path(c[0]).name + ' ' + (c[1] if len(c) > 1 else '') for c in rec.calls]
            self.assertTrue(names[0].startswith('Moss-7.0.0-setup.exe /VERYSILENT'))
            self.assertIn('/SP-', rec.calls[0])
            self.assertTrue(names[1].startswith('instance-fixture.exe'))
            self.assertEqual(names[2].strip(), 'moss-server.exe migrate-keys')
            self.assertEqual(names[3].strip(), 'moss-launcher.exe service-start')
            self.assertEqual((Path(d) / '.moss-parity-words').read_text(), 'words here\n')

    def test_second_machine_setup_installs_only(self):
        with tempfile.TemporaryDirectory() as d:
            ins = Path(d) / 'in'
            ins.mkdir()
            (ins / 'Moss-7.0.0-setup.exe').write_text('x')
            (ins / 'instance-fixture.exe').write_text('x')
            rec = Recorder()
            with mock.patch.object(gw, 'sh', rec), mock.patch.object(gw, 'HOME', Path(d)), \
                    mock.patch.object(gw, 'reset'), mock.patch.object(gw, 'program_dir', return_value=Path(d)):
                gw.setup(mock.Mock(inputs=str(ins), overlay=None, share_ip=None, no_instance=True))
            self.assertEqual(len(rec.calls), 1)
            self.assertIn('/VERYSILENT', rec.calls[0])

    def test_share_config_names_the_address_and_listens_everywhere(self):
        with tempfile.TemporaryDirectory() as d:
            folder = Path(d) / 'inst'
            (folder / 'tls').mkdir(parents=True)
            (folder / 'network.json').write_text(json.dumps(
                {'listen': '127.0.0.1:5199', 'origins': ['https://127.0.0.1:5199'], 'sharing': True}))
            seen = []
            with mock.patch.object(gw, 'FOLDER', folder), mock.patch.object(gw.subprocess, 'run',
                                                                              side_effect=lambda cmd, **k: seen.append(cmd)):
                gw.share_config('192.0.2.7', 5199, program=Path(d) / 'prog')
            config = json.loads((folder / 'network.json').read_text())
            self.assertEqual(config['listen'], '0.0.0.0:5199')
            self.assertIn('https://192.0.2.7:5199', config['origins'])
            self.assertFalse(config['sharing'])
            self.assertIn('subjectAltName=DNS:localhost,IP:127.0.0.1,IP:192.0.2.7', seen[0])


class Shared(unittest.TestCase):
    def test_run_hands_windows_pieces_to_shared_driver(self):
        with mock.patch.object(guest_linux, 'run', return_value=0) as run:
            gw.run(mock.Mock(model_url=None))
        kw = run.call_args.kwargs
        self.assertEqual(kw['folder'], gw.FOLDER)
        self.assertEqual(kw['db'], (gw.psql, gw.open_admin))
        self.assertIs(kw['agent'], gw.install_agent)

    def test_linux_defaults_unchanged(self):
        import inspect
        sig = inspect.signature(guest_linux.run)
        self.assertEqual([p.default for p in sig.parameters.values()][1:], [None] * 4)


class Uninstall(unittest.TestCase):
    def test_fails_when_server_or_task_left(self):
        with tempfile.TemporaryDirectory() as d:
            folder = Path(d)
            (folder / 'running.json').write_text(json.dumps({'origin': 'https://127.0.0.1:5199'}))
            out = Path(d) / 'u.json'

            def fake(*cmd, **kw):
                name = str(cmd[0])
                return mock.Mock(stdout='moss-server.exe 12 Console' if name == 'tasklist' else '')
            with mock.patch.object(gw, 'sh', fake), mock.patch.object(gw, 'FOLDER', folder), \
                    mock.patch.object(gw, 'program_dir', return_value=Path('P')), \
                    mock.patch.object(gw, 'run_uninstaller', return_value=True), \
                    mock.patch.object(gw, 'listening', return_value=False):
                code = gw.uninstall(mock.Mock(out=str(out)))
            self.assertEqual(code, 1)
            self.assertTrue(json.loads(out.read_text())['server_running'])

    def test_passes_when_nothing_left(self):
        with tempfile.TemporaryDirectory() as d:
            folder = Path(d)
            (folder / 'running.json').write_text(json.dumps({'origin': 'https://127.0.0.1:5199'}))
            out = Path(d) / 'u.json'
            with mock.patch.object(gw, 'sh', lambda *a, **k: mock.Mock(stdout='')), mock.patch.object(gw, 'FOLDER', folder), \
                    mock.patch.object(gw, 'program_dir', return_value=Path('P')), \
                    mock.patch.object(gw, 'run_uninstaller', return_value=True), \
                    mock.patch.object(gw, 'listening', return_value=False):
                self.assertEqual(gw.uninstall(mock.Mock(out=str(out))), 0)
                with mock.patch.object(gw, 'listening', return_value=True):
                    self.assertEqual(gw.uninstall(mock.Mock(out=str(out))), 1)


class Orchestrator(unittest.TestCase):
    def test_pack_keeps_driver_and_data_in_repo_layout_and_drops_tests(self):
        import phase8_parity_windows as o
        with tempfile.TemporaryDirectory() as d:
            import zipfile
            names = zipfile.ZipFile(o.pack(Path(d) / 'p.zip')).namelist()
        self.assertIn('rust-spike/cutover/parity/guest_windows.py', names)
        self.assertIn('rust-spike/backup/data/phase8-classification.json', names)
        self.assertFalse([n for n in names if '/test_' in n or n.endswith('.md')])

    def test_pack_carries_manifests_so_the_checklist_has_every_module_row(self):
        import phase8_parity_windows as o
        import parity_core
        import zipfile
        with tempfile.TemporaryDirectory() as d:
            zipfile.ZipFile(o.pack(Path(d) / 'p.zip')).extractall(Path(d) / 'tree')
            packed = [r.id for r in parity_core.build_checklist(Path(d) / 'tree')]
        here = [r.id for r in parity_core.build_checklist()]
        self.assertEqual(len([i for i in packed if i.startswith('module:')]), 40)
        self.assertEqual(packed, here)

    def test_step_commands(self):
        import phase8_parity_windows as o
        self.assertIn('--inputs', o.guest_step('setup'))
        run = o.guest_step('run', 'http://h:1', 'no-agent')
        self.assertIn('--model-url http://h:1', run)
        self.assertIn('--negative no-agent', run)
        self.assertNotIn('--model-url', o.guest_step('uninstall', 'http://h:1'))


class StagedNode(unittest.TestCase):
    def test_puts_node_on_path_and_picks_edge(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / 'node').mkdir()
            (Path(d) / 'node/node.exe').write_text('x')
            env = {'PATH': 'C:\\bin'}
            self.assertTrue(gw.use_staged_node(d, env))
            self.assertTrue(env['PATH'].startswith(str(Path(d) / 'node')))
            self.assertEqual(env['MOSS_BROWSER_CHANNEL'], 'msedge')

    def test_leaves_environment_alone_without_node(self):
        with tempfile.TemporaryDirectory() as d:
            env = {'PATH': 'p'}
            self.assertFalse(gw.use_staged_node(d, env))
            self.assertEqual(env, {'PATH': 'p'})


if __name__ == '__main__':
    unittest.main()
