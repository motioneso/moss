"""Host-side launch-policy checks; native window visibility still needs Windows proof."""
from pathlib import Path
import unittest


SHELL = Path(__file__).resolve().parents[1]


class FirstLaunchConsoleTests(unittest.TestCase):
    def test_desktop_entrypoints_build_as_gui_programs(self):
        for path in ["launcher/src/main.rs", "connect/src/main.rs"]:
            with self.subTest(path=path):
                self.assertIn('#![cfg_attr(windows, windows_subsystem = "windows")]',
                              (SHELL / path).read_text())

    def test_runtime_commands_apply_the_no_window_policy(self):
        source = (SHELL / "launcher/src/runtime.rs").read_text()
        self.assertIn("pub fn quiet_command", source)
        self.assertIn("command.creation_flags(CREATE_NO_WINDOW)", source)
        # All constructor branches, including bundled OpenSSL, must use this policy.
        self.assertEqual(source.count("Command::new("), 1)

    def test_first_run_helpers_use_the_shared_policy(self):
        for path in [
            "launcher/src/main.rs",
            "launcher/src/service.rs",
            "launcher/src/service/windows.rs",
            "connect/src/provision.rs",
            "connect/src/notifier.rs",
            "connect/src/link.rs",
            "launcher/src/app_update.rs",
            "connect/src/disk.rs",
            "app/src/module_admin.rs",
        ]:
            with self.subTest(path=path):
                source = (SHELL / path).read_text()
                self.assertNotIn("Command::new(", source)
                self.assertIn("quiet_command(", source)

    def test_background_groups_do_not_override_no_window(self):
        for path in ["launcher/src/database.rs", "launcher/src/service.rs",
                     "connect/src/reach.rs"]:
            with self.subTest(path=path):
                source = (SHELL / path).read_text()
                self.assertNotIn("0x0000_0008", source)
                self.assertIn("0x0800_0000", source)

    def test_disk_helpers_suppress_the_console_before_spawning(self):
        source = (SHELL.parent / "bundled-db/src/at_rest.rs").read_text()
        body = source.split("fn output_within(", 1)[1].split("/// Windows:", 1)[0]
        self.assertIn("command.creation_flags(crate::cluster::CREATE_NO_WINDOW)", body)
        self.assertLess(body.index("command.creation_flags"), body.index(".spawn()"))

    def test_first_window_requests_focus_after_building_its_webview(self):
        source = (SHELL / "connect/src/main.rs").read_text()
        startup = source.split("fn main()", 1)[1].split("fn build(", 1)[0]
        self.assertIn("window.set_focus();", startup)
        self.assertLess(startup.index("let connect = build("), startup.index("window.set_focus();"))


if __name__ == "__main__":
    unittest.main()
