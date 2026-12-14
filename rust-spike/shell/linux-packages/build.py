#!/usr/bin/env python3
"""Build unsigned distribution launchers from an already staged Linux release.

No downloads or tool installation. Build on the target distribution; its desktop
software tool resolves the declared WebKit/GTK dependencies. An AppImage runtime
must be supplied explicitly, with its expected SHA-256, by the release builder.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
DESKTOP = '''[Desktop Entry]
Type=Application
Name=Moss
Comment=Your private assistant
Exec=moss
Icon=moss
Terminal=false
Categories=Office;Utility;
StartupNotify=true
'''
DEB_DEPENDS = ('python3, libwebkit2gtk-4.1-0, libgtk-3-0t64, libxdo3, '
               'libssl3t64, ca-certificates, openssl, libsecret-1-0, '
    'dbus-user-session, libglib2.0-bin, systemd, policykit-1')
RPM_DEPENDS = ('python3, webkit2gtk4.1, gtk3, libxdo, openssl-libs, '
               'ca-certificates, openssl, libsecret, dbus, glib2, systemd, polkit')


def run(*args):
    subprocess.run([str(a) for a in args], check=True)


def write(root, path, text, mode=0o644):
    target = root / path
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(text)
    target.chmod(mode)
    return target


def validate(staged):
    manifest = json.loads((staged / 'install-manifest.json').read_text())
    if manifest.get('format') != 1 or not isinstance(manifest.get('files'), dict):
        raise ValueError('Expected a staged install manifest')
    for name in ('moss-app', 'moss-server', 'moss-db', 'moss-launcher', 'moss-update',
                 'moss-runner', 'moss-tool-gateway', 'moss-confine'):
        if name not in manifest['files'] or not (staged / name).is_file():
            raise ValueError(f'Missing staged program: {name}')
    if (staged / 'runtime').exists():
        raise ValueError('Use native distro dependencies, not the fixed-path runtime/rootfs closure')
    # This is a release input, not a user data directory. Copy only the stage inventory.
    for name, digest in manifest['files'].items():
        file = staged / name
        if (Path(name).is_absolute() or '..' in Path(name).parts
                or not file.resolve().is_relative_to(staged.resolve())):
            raise ValueError('Stage inventory leaves its program folder')
        if hashlib.sha256(file.read_bytes()).hexdigest() != digest:
            raise ValueError(f'Stage digest mismatch: {name}')
    return manifest


def layout(root, staged, version):
    manifest = validate(staged)
    base = root / 'usr/lib/moss-launcher'
    seed = base / 'seed' / version
    seed.mkdir(parents=True)
    for name in manifest['files']:
        target = seed / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(staged / name, target, follow_symlinks=True)
    shutil.copy2(staged / 'install-manifest.json', seed)
    for name in ('bootstrap.py', 'firewalld_install.py'):
        shutil.copy2(HERE / name, base / name)
    shutil.copy2(HERE.parent / 'tools/install-version.py', base / 'install-version.py')
    shutil.copy2(HERE.parent / 'tools/uninstall.py', base / 'uninstall.py')
    write(root, 'usr/lib/moss-launcher/version', version + '\n')
    write(root, 'usr/bin/moss', '#!/bin/sh\nexec /usr/bin/python3 /usr/lib/moss-launcher/bootstrap.py "$@"\n', 0o755)
    write(root, 'usr/libexec/moss-package-install', '#!/bin/sh\nexec /usr/bin/python3 -I /usr/lib/moss-launcher/firewalld_install.py "$@"\n', 0o755)
    write(root, 'usr/share/polkit-1/actions/org.moss.package-install.policy', '''<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE policyconfig PUBLIC "-//freedesktop//DTD PolicyKit Policy Configuration 1.0//EN" "http://www.freedesktop.org/standards/PolicyKit/1/policyconfig.dtd">
<policyconfig><action id="org.moss.package-install">
<description>Finish installing this Moss instance</description>
<message>Authentication is required to install Moss's firewall service definition.</message>
<defaults><allow_any>no</allow_any><allow_inactive>no</allow_inactive><allow_active>auth_admin</allow_active></defaults>
<annotate key="org.freedesktop.policykit.exec.path">/usr/libexec/moss-package-install</annotate>
</action></policyconfig>
''')
    icon = HERE.parents[2] / 'apps/web/public/icons/icon.svg'
    destination = root / 'usr/share/icons/hicolor/scalable/apps/moss.svg'
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(icon, destination)
    write(root, 'usr/share/applications/moss.desktop', DESKTOP)
    write(root, 'usr/share/metainfo/org.moss.Moss.metainfo.xml', '''<?xml version="1.0" encoding="UTF-8"?>
<component type="desktop-application">
  <id>org.moss.Moss</id><name>Moss</name><summary>Your private assistant</summary>
  <metadata_license>CC0-1.0</metadata_license><project_license>MIT</project_license>
  <launchable type="desktop-id">moss.desktop</launchable>
  <description><p>Moss runs on your computer and keeps your data when removed.</p></description>
</component>
''')


def deb(root, out, version):
    write(root, 'DEBIAN/control', f'''Package: moss-launcher
Version: {version}
Architecture: amd64
Maintainer: Moss maintainers
Section: utils
Priority: optional
Depends: {DEB_DEPENDS}
Description: Moss desktop launcher (unsigned preview)
 Program versions are kept in your home folder, separate from your data.
 Removing this package keeps your data and keys.
''')
    # Removal is an explicit lifecycle action; upgrades must leave running instances alone.
    write(root, 'DEBIAN/prerm', '''#!/bin/sh
set -eu
if [ "$1" = remove ]; then
  exec /usr/bin/python3 -I /usr/lib/moss-launcher/bootstrap.py --package-remove
fi
''', 0o755)
    # Restore servers a previous removal retained. A failure leaves them pending, never the package.
    write(root, 'DEBIAN/postinst', '''#!/bin/sh
set -eu
if [ "$1" = configure ]; then
  /usr/bin/python3 -I /usr/lib/moss-launcher/bootstrap.py --package-restore || true
fi
''', 0o755)
    run('dpkg-deb', '--root-owner-group', '--build', root, out / f'moss-launcher_{version}_amd64.deb')


def rpm(root, out, version, work):
    top = work / 'rpm'
    for part in ('BUILD', 'BUILDROOT', 'RPMS', 'SOURCES', 'SPECS', 'SRPMS'):
        (top / part).mkdir(parents=True)
    # rpmbuild owns BUILDROOT and removes it before %install. The input tree is external.
    spec = write(top, 'SPECS/moss.spec', f'''Name: moss-launcher
Version: {version.replace('-', '.')}
Release: 1
Summary: Moss desktop launcher (unsigned preview)
License: MIT
BuildArch: x86_64
Requires: {RPM_DEPENDS}
AutoReqProv: no
%description
Moss keeps program versions in your home folder, separate from data.
Removing this package keeps your data and keys.
%prep
%build
%install
mkdir -p %{{buildroot}}
cp -a {root}/usr %{{buildroot}}/
%post
/usr/bin/python3 -I /usr/lib/moss-launcher/bootstrap.py --package-restore || true
%preun
if [ "$1" = 0 ]; then
  /usr/bin/python3 -I /usr/lib/moss-launcher/bootstrap.py --package-remove || exit $?
fi
%files
/usr/bin/moss
/usr/lib/moss-launcher
/usr/libexec/moss-package-install
/usr/share/applications/moss.desktop
/usr/share/metainfo/org.moss.Moss.metainfo.xml
/usr/share/polkit-1/actions/org.moss.package-install.policy
/usr/share/icons/hicolor/scalable/apps/moss.svg
''')
    # RPM's automatic stripping would invalidate the version's recorded inventory.
    # The release build owns binary contents; packaging must preserve those bytes.
    run('rpmbuild', '--define', f'_topdir {top}', '--define', '_build_id_links none',
        '--define', '__os_install_post %{nil}', '--define', 'debug_package %{nil}', '-bb', spec)
    for package in (top / 'RPMS').rglob('*.rpm'):
        shutil.copy2(package, out / package.name)


def appimage(root, out, version, runtime, digest, work):
    if hashlib.sha256(runtime.read_bytes()).hexdigest() != digest:
        raise ValueError('AppImage runtime digest mismatch')
    header = runtime.read_bytes()[:11]
    if header[:4] != b'\x7fELF' or header[8:11] != b'AI\x02':
        raise ValueError('Expected an AppImage type-2 x86_64 runtime')
    appdir = work / 'Moss.AppDir'
    shutil.copytree(root / 'usr', appdir / 'usr')
    write(appdir, 'moss.desktop', DESKTOP.replace('Exec=moss', 'Exec=AppRun'))
    shutil.copy2(root / 'usr/share/icons/hicolor/scalable/apps/moss.svg', appdir / 'moss.svg')
    write(appdir, 'AppRun', '''#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
exec /usr/bin/python3 "$root/usr/lib/moss-launcher/bootstrap.py" "$@"
''', 0o755)
    image = work / 'payload.squashfs'
    run('mksquashfs', appdir, image, '-noappend', '-all-root', '-processors', '1')
    target = out / f'Moss-{version}-x86_64.AppImage'
    with target.open('wb') as stream:
        with runtime.open('rb') as source:
            shutil.copyfileobj(source, stream)
        with image.open('rb') as source:
            shutil.copyfileobj(source, stream)
    target.chmod(0o755)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--staged', type=Path, required=True)
    p.add_argument('--version', required=True)
    p.add_argument('--out', type=Path, required=True)
    p.add_argument('--format', choices=('deb', 'rpm', 'appimage'), required=True)
    p.add_argument('--appimage-runtime', type=Path)
    p.add_argument('--appimage-runtime-sha256')
    a = p.parse_args()
    if not re.fullmatch(r'[0-9]+(?:\.[0-9]+){2}(?:[a-z0-9.+-]*)', a.version):
        p.error('Use a package version beginning with three numbers')
    if a.format == 'appimage' and (not a.appimage_runtime or not a.appimage_runtime_sha256):
        p.error('AppImage needs an approved runtime and its SHA-256')
    a.out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='moss-package-') as temporary:
        work = Path(temporary)
        root = work / 'root'
        layout(root, a.staged.resolve(), a.version)
        if a.format == 'deb':
            deb(root, a.out.resolve(), a.version)
        elif a.format == 'rpm':
            rpm(root, a.out.resolve(), a.version, work)
        else:
            appimage(root, a.out.resolve(), a.version, a.appimage_runtime,
                     a.appimage_runtime_sha256, work)
    print(f'Built unsigned {a.format}; distribution qualification is a separate gate')


if __name__ == '__main__':
    main()
