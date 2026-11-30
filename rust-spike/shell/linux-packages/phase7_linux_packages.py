#!/usr/bin/env python3
"""Operator-assisted phase7_linux_packages gate on a fresh standard-user desktop VM.

Install/remove/reinstall and app launch MUST use the desktop software tool and app
menu. This runner never invokes apt, dnf, rpm install, or the launcher. It checks the
real package database, server, account and retained fixture after the operator acts.
Run separately on Ubuntu 24.04 and Fedora 45. Never run on an existing Moss account.
"""
import argparse
import http.cookiejar
import json
import os
from pathlib import Path
import secrets
import ssl
import subprocess
import time
import urllib.request


def package_installed(distro):
    args = (['dpkg-query', '-W', '-f=${db:Status-Status}', 'moss-launcher'] if distro == 'ubuntu'
            else ['rpm', '-q', 'moss-launcher'])
    result = subprocess.run(args, capture_output=True, text=True, timeout=20)
    return result.returncode == 0 and (distro != 'ubuntu' or result.stdout == 'installed')


def wait(assertion, label, seconds=600):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if assertion():
            print('PASS:', label, flush=True)
            return
        time.sleep(1)
    raise AssertionError(label)


def opener(folder):
    running = json.loads((folder / 'running.json').read_text())
    # The real listener is local; trust only the fresh fixture's public certificate.
    origin = running['origin']
    if not origin.startswith(('https://localhost:', 'https://127.0.0.1:')):
        raise AssertionError('Expected the isolated VM loopback server')
    context = ssl.create_default_context(cafile=str(folder / 'tls/certificate.pem'))
    client = urllib.request.build_opener(urllib.request.HTTPSHandler(context=context),
                                         urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
    return origin, client


def request(origin, client, route, body=None):
    req = urllib.request.Request(origin + route,
                                 data=json.dumps(body).encode() if body is not None else None,
                                 headers={'Origin': origin, 'Content-Type': 'application/json'})
    with client.open(req, timeout=60) as response:
        if response.status != 200:
            raise AssertionError('Native server API failed')
        return json.load(response)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--fresh-vm', action='store_true', required=True)
    p.add_argument('--package', type=Path, required=True)
    p.add_argument('--evidence', type=Path, required=True)
    a = p.parse_args()
    if os.geteuid() == 0:
        p.error('Run in the fresh VM as its ordinary desktop user')
    os_release = dict(line.split('=', 1) for line in Path('/etc/os-release').read_text().splitlines() if '=' in line)
    distro = os_release.get('ID', '').strip('"')
    version = os_release.get('VERSION_ID', '').strip('"')
    if (distro, version) not in (('ubuntu', '24.04'), ('fedora', '45')):
        p.error('This gate qualifies Ubuntu 24.04 and Fedora 45 only')
    if not a.package.is_file() or a.evidence.exists():
        p.error('Provide the downloaded package and a new evidence directory')
    data = Path(os.environ.get('XDG_DATA_HOME') or Path.home() / '.local/share') / 'moss'
    programs = Path.home() / '.local/lib/moss'
    if data.exists() or programs.exists() or package_installed(distro):
        p.error('Use a fresh test-user VM with no Moss installation or data')
    a.evidence.mkdir(parents=True)
    events = []
    def checkpoint(label):
        events.append(label)
        (a.evidence / 'result.json').write_text(json.dumps({'distro': distro, 'version': version,
                                                           'events': events, 'complete': False}, indent=2) + '\n')
    input('Open the package in the desktop software tool, install it, then press Enter here. ')
    wait(lambda: package_installed(distro), 'desktop-installed package is registered')
    checkpoint('installed through desktop software tool (operator action)')
    input('Open Moss from the app menu, choose This computer and finish recovery setup; do not capture recovery words. Press Enter here. ')
    folder = data / 'servers/default'
    wait(lambda: (folder / 'running.json').is_file(), 'native instance started from the app menu')
    origin, client = opener(folder)
    account = {'name': 'Linux package proof', 'email': 'package-proof@example.test',
               'password': secrets.token_urlsafe(32)}
    request(origin, client, '/api/auth/sign-up/email', account)
    before = request(origin, client, '/api/me')
    marker = secrets.token_bytes(32)
    (folder / 'package-gate-fixture').write_bytes(marker)
    receipt = json.loads((folder / 'firewalld-service.json').read_text()) if (folder / 'firewalld-service.json').exists() else None
    checkpoint('native server created an owner account; fixture planted')
    input('Quit the Moss window. Remove Moss in the desktop software tool, then press Enter here. ')
    wait(lambda: not package_installed(distro), 'desktop software tool removed the package')
    wait(lambda: not (folder / 'running.json').exists(), 'instance listener stopped on uninstall')
    if (folder / 'package-gate-fixture').read_bytes() != marker:
        raise AssertionError('Uninstall lost the retained fixture')
    if (programs / 'moss-launcher').exists():
        raise AssertionError('Uninstall left its stable program launcher')
    checkpoint('uninstall stopped instance and removed programs; synthetic data retained')
    input('Install the same package again with the desktop software tool. Open Moss from the app menu and press Enter here. ')
    wait(lambda: package_installed(distro) and (folder / 'running.json').is_file(), 'reinstall started the retained instance')
    origin, client = opener(folder)
    request(origin, client, '/api/auth/sign-in/email', {'email': account['email'], 'password': account['password']})
    if request(origin, client, '/api/me') != before or (folder / 'package-gate-fixture').read_bytes() != marker:
        raise AssertionError('Reinstall did not retain the owner account and fixture')
    if receipt:
        after = json.loads((folder / 'firewalld-service.json').read_text())
        if after['token'] != receipt['token']:
            raise AssertionError('Reinstall changed the public firewall ownership token')
    checkpoint('fresh sign-in and synthetic data survived reinstall')
    result = {'distro': distro, 'version': version, 'events': events, 'complete': True,
              'not_proven': ['real package signing', 'AppImage terminal-free launch', 'other distributions']}
    (a.evidence / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
    print('PASS phase7_linux_packages:', distro, version, '(graphical actions performed by VM operator)')


if __name__ == '__main__':
    main()
