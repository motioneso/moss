"""Fail closed before a screen rehearsal can consume a registry-contaminated copy."""
import unittest

from news_browser_fixture import require_news_offer


class NewsBrowserFixtureTests(unittest.TestCase):
    def test_f47_catalog_without_news_requires_fresh_copy(self):
        with self.assertRaisesRegex(RuntimeError, 'fresh disposable copy.*before.*registry'):
            require_news_offer((200, {'modules': [
                {'id': 'wellness', 'source': 'test-registry', 'installedVersion': '0.1.1'}
            ]}))

    def test_fresh_bundled_offer_can_be_installed_in_browser(self):
        offer = {'id': 'news', 'source': 'moss', 'installedVersion': None}
        self.assertEqual(require_news_offer((200, {'modules': [offer]})), offer)

    def test_catalog_failure_cannot_be_mistaken_for_missing_package(self):
        for response in ((503, {}), (200, {}), (200, 'unavailable')):
            with self.subTest(response=response), self.assertRaisesRegex(RuntimeError, 'catalog'):
                require_news_offer(response)

    def test_already_installed_copy_does_not_prove_catalog_install(self):
        with self.assertRaisesRegex(RuntimeError, 'already installed'):
            require_news_offer((200, {'modules': [
                {'id': 'news', 'source': 'moss', 'installedVersion': '0.1.3'}
            ]}))


if __name__ == '__main__':
    unittest.main()
