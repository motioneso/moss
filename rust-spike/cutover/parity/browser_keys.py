"""Browser click-through of Settings > Modules > Finance > Keys (JS-493), run on the host.

The test VM's server is reached through an ssh tunnel on the same port, so the page origin matches.
Usage: browser_keys.py ORIGIN EMAIL PASSWORD OUT_DIR DEMOTE_CMD PROMOTE_CMD

As admin: open the Finance module page, see both fields as Not set, save each through the form,
see Saved, and see the typed value gone from the page. Then DEMOTE_CMD (a shell command) makes the same account a non-admin, and the page must show no
Keys section. PROMOTE_CMD restores it. Cropped pictures go to OUT_DIR. Exit 0 when every step held.
"""
import subprocess
import sys
from pathlib import Path

from playwright.sync_api import sync_playwright

origin, a_mail, a_pass, out, demote, promote = sys.argv[1:7]
out = Path(out)
out.mkdir(parents=True, exist_ok=True)
SENTINEL = {'clientId': 'BROWSERKEY-id-4f2a91', 'clientSecret': 'BROWSERKEY-secret-8c3d07'}
results = []


def step(name, ok, detail=''):
    results.append((name, bool(ok), detail))
    print(('PASS ' if ok else 'FAIL ') + name + (f' ({detail})' if detail else ''), flush=True)


def sign_in(ctx, mail, password):
    r = ctx.request.post(origin + '/api/auth/sign-in/email', data={'email': mail, 'password': password},
                         headers={'Origin': origin})
    return r.status


with sync_playwright() as p:
    browser = p.chromium.launch()
    # Admin
    ctx = browser.new_context(ignore_https_errors=True, viewport={'width': 1100, 'height': 900})
    step('admin signs in', sign_in(ctx, a_mail, a_pass) == 200)
    page = ctx.new_page()
    page.goto(origin + '/settings/modules?module=finance&source=moss')
    section = page.locator('section', has=page.get_by_role('heading', name='Keys'))
    section.wait_for(timeout=30000)
    step('admin sees the Keys section', section.count() == 1)
    step('both fields start as Not set', section.get_by_text('Not set').count() == 2)
    section.screenshot(path=str(out / 'keys-admin-before.png'))
    for field, label in (('clientId', 'Client id'), ('clientSecret', 'Secret')):
        row = section.locator('.catalog-row', has_text=label)
        row.get_by_role('button', name='Add').click()
        box = row.locator(f'input[id="key-plaid-keys-{field}"]')
        step(f'{field} input hides what is typed', box.get_attribute('type') == 'password')
        box.fill(SENTINEL[field])
        row.get_by_role('button', name='Save').click()
        row.get_by_text('Saved').wait_for(timeout=15000)
    step('both fields show Saved', section.get_by_text('Saved').count() == 2)
    body = page.content() + page.inner_text('body')
    step('no typed value stays on the page', not any(v in body for v in SENTINEL.values()))
    section.screenshot(path=str(out / 'keys-admin-after.png'))
    page.reload()
    section.wait_for(timeout=30000)
    step('after a reload the fields still show Saved and no value', section.get_by_text('Saved').count() == 2
         and not any(v in page.content() for v in SENTINEL.values()))
    # Non-admin: sign-up closes once an owner exists, so the same account is switched to
    # non-admin in the database for this part and switched back afterwards.
    subprocess.run(demote, shell=True, check=True)
    try:
        other = browser.new_context(ignore_https_errors=True, viewport={'width': 1100, 'height': 900})
        step('the account signs in again', sign_in(other, a_mail, a_pass) == 200)
        op = other.new_page()
        op.goto(origin + '/settings/modules?module=finance&source=moss')
        op.get_by_role('main').wait_for(timeout=30000)
        op.wait_for_timeout(6000)
        page_text = op.inner_text('main')
        step('non-admin sees no Keys section and no key input', op.get_by_role('heading', name='Keys').count() == 0
             and op.locator('input[id^="key-"]').count() == 0, page_text.replace('\n', ' / ')[:80])
        op.screenshot(path=str(out / 'keys-non-admin.png'), clip={'x': 0, 'y': 0, 'width': 1100, 'height': 500})
    finally:
        subprocess.run(promote, shell=True, check=True)
    browser.close()

sys.exit(0 if all(r[1] for r in results) else 1)
