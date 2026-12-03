#!/usr/bin/env python3
"""The same installer ownership assertions must fail with their guard removed."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
REMOVED = '    pass  # removed by negative control\n'
CONTROLS = [
    ('foreign-overwrite',
     "    if definition.exists() and (not existing or definition.read_text() != xml(receipt)):\n"
     "        raise ValueError('A foreign firewall definition already uses this instance name')\n",
     REMOVED, 'test_foreign_definition_is_not_overwritten', 'ValueError not raised'),
    ('foreign-uninstall',
     "    if definition.is_symlink() or (definition.exists() and definition.read_text() != xml(receipt)):\n"
     "        raise ValueError('Firewall definition changed; leave it for the owner')\n",
     REMOVED, 'test_changed_definition_refuses_uninstall', 'ValueError not raised'),
    ('shared-service-name',
     "    return f'moss-{uid}-' + ",
     "    return 'moss-' + ",
     'test_each_account_gets_its_own_definition_for_its_default_server',
     'A foreign firewall definition already uses this instance name'),
    ('stale-home-skip',
     "            if home_owned_by_other(home, uid):\n"
     "                warn(f'skipped owner {uid}: its recorded home now belongs to another account')\n"
     "                continue\n",
     '',
     'test_recorded_home_owned_by_another_account_is_skipped_at_removal',
     'Expected \'command\' to not have been called'),
    ('restore-keeps-removable',
     "            record['removed'] = False\n",
     '',
     'test_failed_reload_leaves_servers_pending_and_removable',
     'package removal must still find the written definition'),
    ('forged-rule-service',
     " or (\n                    rule.get('manager') == 'firewalld' and rule.get('service') != own)",
     '',
     'test_removal_refuses_a_rule_record_naming_another_accounts_service',
     'ValueError not raised'),
    ('receipt-regular-file',
     "        if not stat.S_ISREG(os.fstat(fd).st_mode):\n"
     "            raise ValueError('Refusing a redirected installer receipt')\n",
     '',
     'test_receipt_that_is_not_a_regular_file_is_refused_without_blocking',
     'does not match'),
]


def main():
    source = (HERE / 'firewalld_install.py').read_text()
    for name, guard, replacement, test, expected in CONTROLS:
        if source.count(guard) != 1:
            raise AssertionError('Negative control anchor changed: ' + name)
        with tempfile.TemporaryDirectory(prefix='moss-package-negative-') as temporary:
            root = Path(temporary)
            shutil.copy2(HERE / 'test_packages.py', root)
            (root / 'firewalld_install.py').write_text(source.replace(guard, replacement))
            result = subprocess.run([sys.executable, '-m', 'unittest',
                                     'test_packages.FirewallInstaller.' + test],
                                    cwd=root, capture_output=True, text=True)
            if result.returncode != 1 or expected not in result.stderr:
                raise AssertionError('Expected the ownership assertion to fail: ' + name)
            print(f'PASS negative {name}: same ownership test exited 1 with guard removed')
    # Restore the reviewed UID-reuse failure and require the same regression to fail.
    anchor = '        if offline:\n'
    if source.count(anchor) != 1:
        raise AssertionError('UID-reuse regression anchor changed')
    with tempfile.TemporaryDirectory(prefix='moss-package-uid-regression-') as temporary:
        root = Path(temporary)
        shutil.copy2(HERE / 'test_packages.py', root)
        before = ("        if changed_home:\n"
                  "            raise RuntimeError('Installer owner changed; restore the original account before removal')\n")
        (root / 'firewalld_install.py').write_text(source.replace(anchor, before + anchor))
        result = subprocess.run([sys.executable, '-m', 'unittest',
                                 'test_packages.FirewallInstaller.test_reused_uid_cleans_both_homes_without_using_the_replacement_bus'],
                                cwd=root, capture_output=True, text=True)
        if result.returncode != 1 or 'restore the original account before removal' not in result.stderr:
            raise AssertionError('Expected the reviewed UID-reuse failure')
        print('PASS regression reused-owner: same test fails with the reviewed owner-home refusal restored')
    # Exercise the same live-process, foreign-link and multi-version assertions
    # after removing each guard in a disposable copy of the real helpers.
    source = (HERE / 'bootstrap.py').read_text()
    controls = [
        ('notifier-role',
         "            if fields[1:] != [b'notifier', b'run']:\n"
         '                continue\n',
         '',
         'test_removal_stops_own_notifier_but_keeps_window_and_foreign_notifier',
         'RuntimeError not raised'),
        ('notifier-install-boundary',
         "not executable.is_relative_to(root / 'versions')",
         # Broaden only to the disposable test parent, never to real host processes.
         'not executable.is_relative_to(root.parent)',
         'test_removal_stops_own_notifier_but_keeps_window_and_foreign_notifier',
         'A foreign installation notifier must keep running'),
        ('version-preflight',
         '    for version in versions:\n'
         '        uninstaller.uninstall(version, validate_only=True)\n',
         '',
         'test_changed_later_version_leaves_every_version_and_selector_intact',
         'preflight must precede removal of any version'),
        ('offline-live-process',
         "                if any(uninstaller.running_from(p, programs().resolve())\n"
         "                       for p in Path('/proc').iterdir() if p.name.isdecimal()):\n"
         "                    raise RuntimeError('Moss is still running without its sign-in service; stop it before removal')\n",
         '',
         'test_logged_out_removal_disables_unit_without_a_user_bus',
         'RuntimeError not raised'),
        ('offline-foreign-link',
         "                    if not link.is_symlink() or link.resolve() != unit.resolve():\n"
         "                        raise RuntimeError('Moss sign-in link changed; leave it for the owner')\n",
         '',
         'test_logged_out_removal_disables_unit_without_a_user_bus',
         'RuntimeError not raised'),
        ('offline-replacement-bus',
         "            if not offline and user_manager_answers(runtime):\n",
         "            if user_manager_answers(runtime):\n",
         'test_reused_uid_removal_does_not_contact_the_replacement_bus',
         'CalledProcessError'),
        ('launch-prompt',
         '    pending_setup(data)\n',
         "    subprocess.run(['pkexec', '/usr/libexec/moss-package-install'])\n",
         'test_launch_never_asks_for_authorization_and_opens_with_pending_servers',
         'Expected \'run\' to not have been called'),
    ]
    for name, guard, replacement, test, expected in controls:
        if source.count(guard) != 1:
            raise AssertionError('Negative control anchor changed: ' + name)
        with tempfile.TemporaryDirectory(prefix='moss-package-negative-') as temporary:
            root = Path(temporary)
            package = root / 'rust-spike/shell/linux-packages'
            package.mkdir(parents=True)
            for filename in ('test_packages.py', 'build.py', 'firewalld_install.py'):
                shutil.copy2(HERE / filename, package / filename)
            (package / 'bootstrap.py').write_text(source.replace(guard, replacement))
            tools = package.parent / 'tools'
            tools.mkdir()
            for filename in ('install-version.py', 'uninstall.py'):
                shutil.copy2(HERE.parent / 'tools' / filename, tools / filename)
            icon = root / 'apps/web/public/icons/icon.svg'
            icon.parent.mkdir(parents=True)
            shutil.copy2(HERE.parents[2] / 'apps/web/public/icons/icon.svg', icon)
            result = subprocess.run([sys.executable, '-m', 'unittest',
                                     'test_packages.PackageInputs.' + test],
                                    cwd=package, capture_output=True, text=True)
            if result.returncode != 1 or expected not in result.stderr:
                raise AssertionError('Expected the preservation assertion to fail: ' + name)
            print(f'PASS negative {name}: same preservation test exited 1 with guard removed')


if __name__ == '__main__':
    main()
