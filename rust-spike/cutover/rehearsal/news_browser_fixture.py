"""News screen-fixture preflight, before adding any synthetic registry.

A registry refresh permanently ends the cached-bundle bootstrap window, including
when that registry is later removed. Never erase installer history to reopen it.
Start from a fresh disposable moved copy, run this preflight, then install News
through its catalog screen before configuring another module's test registry.
"""


def require_news_offer(response):
    """Check the real GET /api/modules/catalog-view response; change no state."""
    status, catalog = response
    if status != 200 or not isinstance(catalog, dict) or not isinstance(catalog.get('modules'), list):
        raise RuntimeError(f'News fixture catalog could not be read (HTTP {status})')
    offer = next((item for item in catalog['modules'] if item.get('id') == 'news'), None)
    if offer is None:
        raise RuntimeError('News is absent: use a fresh disposable copy and install News before '
                           'adding any test registry; removing a registry does not reopen bundled offers')
    if offer.get('installedVersion'):
        raise RuntimeError('News is already installed; this copy cannot prove a fresh catalog install')
    return offer
