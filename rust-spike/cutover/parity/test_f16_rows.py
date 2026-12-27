"""F16 fixture and checker sensitivity, without a database, network or VM."""
import base64
import datetime
import hashlib
import unittest
import urllib.parse
import xml.etree.ElementTree as ET
from unittest import mock

import job_rows_fixtures as rows
import public_news_fixture


class PublicFeed(unittest.TestCase):
    def test_feed_is_current_rss_inside_the_preview_input_limit(self):
        now = datetime.datetime(2026, 12, 12, 8, 30, tzinfo=datetime.timezone.utc)
        fixture = public_news_fixture.make(now, 'f16-test')
        url = urllib.parse.urlsplit(fixture['feedUrl'])
        body = base64.b64decode(urllib.parse.unquote(url.path.removeprefix('/base64/')))
        self.assertEqual(url.scheme, 'https')
        self.assertEqual(url.hostname, 'httpbingo.org')
        self.assertIsNone(url.port)
        self.assertLessEqual(len(fixture['feedUrl']), 512)
        self.assertEqual(hashlib.sha256(body).hexdigest(), fixture['feedSha256'])
        item = ET.fromstring(body).find('channel/item')
        self.assertEqual(item.findtext('title'), 'f16-test')
        self.assertEqual(item.findtext('pubDate'), 'Sat, 12 Dec 2026 08:30:00 GMT')


class NewsRows(unittest.TestCase):
    def test_preview_uses_the_public_fixture_and_its_policy_domain(self):
        fixture = public_news_fixture.make()
        client = mock.Mock()
        client.call.side_effect = [(200, {'status': 'ok', 'confirmationId': 'preview'}),
                                   (201, {'source': {'id': 'source'}})]
        sql = mock.Mock()
        with mock.patch.object(rows, '_owner_id', return_value='owner'):
            self.assertEqual(rows._news_source(client, {'fx': fixture, 'sql': sql}), ('source', None))
        self.assertEqual(client.call.call_args_list[0].args,
                         ('POST', '/api/m/news/sources/preview', {'input': fixture['feedUrl']}))
        statements = '\n'.join(c.args[0] for c in sql.call_args_list)
        self.assertIn("'httpbingo.org'", statements)
        self.assertNotIn('feeds.proof.test', statements)

    def test_refresh_rejects_a_completed_run_with_no_fixture_story(self):
        client = mock.Mock()
        client.call.return_value = (200, {'stories': []})
        with mock.patch.object(rows, '_news_source', return_value=('source', None)), \
                mock.patch.object(rows, 'job_runs', return_value=[]), \
                mock.patch.object(rows, 'wait_job', return_value={'state': 'completed'}), \
                mock.patch.object(rows.time, 'monotonic', side_effect=[0, 121]):
            verdict, why = rows.job_news_refresh(client, {'fx': {'feedMarker': 'missing'}})
        self.assertEqual(verdict, 'fail')
        self.assertIn('no story', why)

    def test_refresh_requires_the_story_read_back_through_overview(self):
        client = mock.Mock()
        client.call.return_value = (200, {'stories': [{'title': 'fresh-marker'}]})
        with mock.patch.object(rows, '_news_source', return_value=('source', None)), \
                mock.patch.object(rows, 'job_runs', return_value=[]), \
                mock.patch.object(rows, 'wait_job', return_value={'state': 'completed'}):
            self.assertEqual(rows.job_news_refresh(client, {'fx': {'feedMarker': 'fresh-marker'}}), ('pass', ''))
        client.call.assert_called_once_with('GET', '/api/m/news/overview')

    def test_revalidate_rejects_completed_work_that_leaves_the_source_unhealthy(self):
        sql = mock.Mock(side_effect=[[], ['temporarily_unavailable']])
        with mock.patch.object(rows, '_news_source', return_value=('source', None)), \
                mock.patch.object(rows, 'job_runs', return_value=[]), \
                mock.patch.object(rows, 'advance_schedule'), \
                mock.patch.object(rows, 'wait_job', return_value={'state': 'completed'}):
            verdict, why = rows.job_news_revalidate(None, {'fx': {'publicNews': True}, 'sql': sql})
        self.assertEqual(verdict, 'fail')
        self.assertIn('temporarily_unavailable', why)
        self.assertIn("health_status = 'temporarily_unavailable'", sql.call_args_list[0].args[0])


if __name__ == '__main__':
    unittest.main()
