import unittest
from unittest import mock
import guest_jobs

class IsolationProbe(unittest.TestCase):
    def probe(self, removed=False, leaks=False):
        owner=[{'id':'owner-run'}]
        def sql(query, role=None, actor=None):
            if query.startswith('SELECT count(*)'):return ['8' if not inserted[0] else '9']
            if query.startswith('INSERT'):inserted[0]=True; return []
            if query.startswith('DELETE'):return []
            if role:return ['other-run','owner-run'] if leaks and actor else ['other-run'] if actor else []
            return ['owner-run','other-run']
        inserted=[False]
        with mock.patch.object(guest_jobs.core,'job_runs',return_value=owner), mock.patch.object(guest_jobs,'psql',side_effect=sql), mock.patch.object(guest_jobs.uuid,'uuid4',side_effect=['other-actor','other-run']):
            return guest_jobs.isolation(object(),removed)
    def test_background_jobs_do_not_fail_owner_probe(self):
        self.assertEqual(self.probe()['status'],'pass')
    def test_removed_route_guard_still_fails(self):
        self.assertEqual(self.probe(removed=True)['status'],'fail')
    def test_other_actor_exposure_still_fails(self):
        self.assertEqual(self.probe(leaks=True)['status'],'fail')

if __name__=='__main__':unittest.main()
