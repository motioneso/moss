"""Host controls for synthetic client preparation and crossing verdicts."""
import tempfile
from pathlib import Path
import unittest
from unittest.mock import Mock
import client_crossing as crossing

class Prep(unittest.TestCase):

    def test_document_agent_signin_stays_in_its_account_even_under_a_home(self):
        with tempfile.TemporaryDirectory() as tmp:
            runner = Path(tmp) / 'person-home' / 'moved-instance' / 'runner'
            account = crossing.document_agent_account(runner, 'owner', '/fixture/agent.py')
            signin = Path(account['sign_in_home'])
            self.assertTrue(signin.is_relative_to(runner / 'accounts' / 'owner'))
            self.assertTrue(signin.is_dir())
            self.assertFalse(account['person_home'])
            other = crossing.document_agent_account(runner, 'other', '/fixture/agent.py')
            self.assertNotEqual(signin, Path(other['sign_in_home']))
            self.assertEqual(account, crossing.document_agent_account(runner, 'owner', '/fixture/agent.py'))

    def test_document_agent_rejects_a_path_as_an_account(self):
        with tempfile.TemporaryDirectory() as tmp:
            for owner in ('../other', '/outside', '', 'A'):
                with self.subTest(owner=owner), self.assertRaises(ValueError):
                    crossing.document_agent_account(Path(tmp), owner, '/fixture/agent.py')

    def test_retry_does_not_reuse_a_certificate_folder(self):
        with tempfile.TemporaryDirectory() as tmp:
            first = crossing.fresh_import_data(tmp)
            (first / 'dev-tls').mkdir()
            second = crossing.fresh_import_data(tmp)
            self.assertNotEqual(first, second)
            self.assertFalse((second / 'dev-tls').exists())
            self.assertEqual(second.stat().st_mode & 0o777, 0o700)
            self.assertTrue((first / 'dev-tls').exists())

    def test_activation_failure_keeps_the_live_source_for_retry(self):
        with tempfile.TemporaryDirectory() as tmp:
            stack = Mock()
            marker = Path(tmp) / 'held'
            with self.assertRaisesRegex(RuntimeError, 'activate'):
                with crossing.retained_source(stack, marker):
                    raise RuntimeError('activate failed')
            stack.close.assert_not_called()
            self.assertTrue(marker.exists())
            with crossing.retained_source(stack, marker):
                pass
            stack.close.assert_called_once()

    def test_keyring_and_permission_preflight_are_not_omitted(self):
        adapter = Mock()
        crossing.prepare_desktop(adapter)
        self.assertEqual(adapter.mock_calls, [unittest.mock.call.keyring_start(), unittest.mock.call.allow_test_prompts()])

    def test_front_reclaims_after_reboot_instead_of_trusting_saved_number(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / 'front-port').write_text('5180')
            reserve = Mock(return_value='5181')
            self.assertEqual(crossing.claim_front(tmp, reserve), 5181)
            reserve.assert_called_once()
            self.assertEqual((Path(tmp) / 'front-port').read_text(), '5181')

    def test_front_rejects_an_unreserved_port(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(ValueError):
                crossing.claim_front(tmp, lambda: '1533')

    def test_cleanup_reads_project_labels_instead_of_container_ids(self):

        def docker(args, **kwargs):
            return 'abcd1234' if any((x in args for x in ('-q', '-aq', '--quiet'))) else 'js440-export-fixture\n'
        self.assertEqual(crossing.fixture_projects(docker), {'js440-export-fixture'})

    def test_cleanup_refuses_an_unexpected_guest_project(self):
        with self.assertRaisesRegex(RuntimeError, 'refusing cleanup'):
            crossing.fixture_projects(lambda *a, **k: 'other-project')

class Crossing(unittest.TestCase):

    def test_script_and_read_do_not_prove_a_visible_application(self):
        # F35 reached an authenticated document with the script tag but no chat UI.
        row = dict.fromkeys(('installed_before', 'launched_before', 'standalone_before', 'standalone_after', 'same_profile', 'same_origin', 'launched_after', 'rust_dom', 'authenticated_read', 'worker_replaced'), True)
        row['control'] = {'rust_dom': False, 'authenticated_read': False}
        self.assertFalse(crossing.installed(row))
        self.assertFalse(crossing.installed({**row, 'app_visible': False}))

    def test_installed_rejects_fresh_profile_and_stale_shell(self):
        row = dict.fromkeys(('installed_before', 'launched_before', 'standalone_before', 'standalone_after', 'same_profile', 'same_origin', 'launched_after', 'rust_dom', 'authenticated_read', 'worker_replaced', 'app_visible'), True)
        row['control'] = {'rust_dom': False, 'authenticated_read': False}
        self.assertFalse(crossing.installed({**row, 'control': None}))
        self.assertTrue(crossing.installed(row))
        for key in row:
            with self.subTest(key=key):
                self.assertFalse(crossing.installed({**row, key: False} if key != 'control' else {**row, 'control': {}}))

    def test_draft_requires_visible_text_at_identical_origin(self):
        row = dict.fromkeys(('typed_before', 'saved_before', 'same_profile', 'same_origin', 'visible_after', 'restored_visible'), True)
        row['control_visible'] = False
        self.assertTrue(crossing.draft(row))
        for key in row:
            with self.subTest(key=key):
                self.assertFalse(crossing.draft({**row, key: key == 'control_visible'}))

    def test_upload_requires_real_retry_and_matching_bytes(self):
        row = dict(total_bytes=2097152, bytes_in_flight=65536, interrupted=True, failure_visible=True, retry_success=True, retry_ui=True, control_failed=True, expected_digest='a' * 64, stored_digest='a' * 64)
        self.assertTrue(crossing.upload(row))
        for key, value in [('bytes_in_flight', None), ('bytes_in_flight', 0), ('retry_ui', False), ('control_failed', False), ('bytes_in_flight', 2097152), ('interrupted', False), ('failure_visible', False), ('retry_success', False), ('expected_digest', ''), ('stored_digest', 'wrong')]:
            with self.subTest(key=key):
                self.assertFalse(crossing.upload({**row, key: value}))

    def test_controls_cannot_be_omitted(self):
        self.assertEqual(crossing.judge({}), {'installed': False, 'draft': False, 'upload': False})
