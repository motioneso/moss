#!/usr/bin/env python3
"""The same installer ownership assertions must fail with their guard removed."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
CONTROLS = [
    ('foreign-overwrite',
     "    if definition.exists() and (not existing or definition.read_text() != xml(receipt)):\n"
     "        raise ValueError('A foreign firewall definition already uses this instance name')\n",
     'test_foreign_definition_is_not_overwritten'),
    ('foreign-uninstall',
     "    if definition.is_symlink() or (definition.exists() and definition.read_text() != xml(receipt)):\n"
     "        raise ValueError('Firewall definition changed; leave it for the owner')\n",
     'test_changed_definition_refuses_uninstall'),
]


def main():
    source = (HERE / 'firewalld_install.py').read_text()
    for name, guard, test in CONTROLS:
        if source.count(guard) != 1:
            raise AssertionError('Negative control anchor changed: ' + name)
        with tempfile.TemporaryDirectory(prefix='moss-package-negative-') as temporary:
            root = Path(temporary)
            shutil.copy2(HERE / 'test_packages.py', root)
            (root / 'firewalld_install.py').write_text(source.replace(guard, '    pass  # removed by negative control\n'))
            result = subprocess.run([sys.executable, '-m', 'unittest',
                                     'test_packages.FirewallInstaller.' + test],
                                    cwd=root, capture_output=True, text=True)
            if result.returncode != 1 or 'ValueError not raised' not in result.stderr:
                raise AssertionError('Expected the ownership assertion to fail: ' + name)
            print(f'PASS negative {name}: same ownership test exited 1 with guard removed')
    # Remove only the multi-version preflight. The normal removal still refuses the
    # changed later file, but must now fail the assertion that the earlier files survive.
    source = (HERE / 'bootstrap.py').read_text()
    guard = ('    for version in versions:\n'
             '        uninstaller.uninstall(version, validate_only=True)\n')
    if source.count(guard) != 1:
        raise AssertionError('Negative control anchor changed: version-preflight')
    with tempfile.TemporaryDirectory(prefix='moss-package-preflight-') as temporary:
        root = Path(temporary)
        package = root / 'rust-spike/shell/linux-packages'
        package.mkdir(parents=True)
        for name in ('test_packages.py', 'build.py', 'firewalld_install.py'):
            shutil.copy2(HERE / name, package / name)
        (package / 'bootstrap.py').write_text(source.replace(guard, ''))
        tools = package.parent / 'tools'
        tools.mkdir()
        for name in ('install-version.py', 'uninstall.py'):
            shutil.copy2(HERE.parent / 'tools' / name, tools / name)
        icon = root / 'apps/web/public/icons/icon.svg'
        icon.parent.mkdir(parents=True)
        shutil.copy2(HERE.parents[2] / 'apps/web/public/icons/icon.svg', icon)
        result = subprocess.run([sys.executable, '-m', 'unittest',
                                 'test_packages.PackageInputs.test_changed_later_version_leaves_every_version_and_selector_intact'],
                                cwd=package, capture_output=True, text=True)
        if result.returncode != 1 or 'preflight must precede removal of any version' not in result.stderr:
            raise AssertionError('Expected the version preflight assertion to fail')
        print('PASS negative version-preflight: same preservation test exited 1 with guard removed')


if __name__ == '__main__':
    main()
