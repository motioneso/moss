"""The archive control must read a real other file after a completed run."""
import unittest
from unittest.mock import patch

import moved_local_jobs as jobs


class ArchiveControlTest(unittest.TestCase):
    def check(self, state='completed', missing=False):
        reads = []
        person = jobs.archive.PERSON_TEXT
        generated = jobs.archive.MARKER + '\n**user:** question\n**assistant:** answer'

        def read(path):
            reads.append(path)
            return person if path == 'person.md' else None if missing else generated

        def row(client, ctx):
            verdict = jobs.archive.judge_run({'state': state}, True)
            if verdict[0] != 'pass':
                return verdict
            return jobs.archive.judge_archive('day', jobs.archive._read('generated.md'),
                                              jobs.archive._read('person.md'), person, 'question', 'answer')

        with patch.object(jobs.archive, 'job_chat_archive_day', row), patch.object(jobs.archive, '_read', read):
            return jobs.archive_pair(None, {}), reads

    def test_other_file_really_read_and_rejected(self):
        result, reads = self.check()
        self.assertTrue(result['proven'])
        self.assertEqual(reads, ['generated.md', 'person.md', 'person.md'])
        self.assertEqual(result['evidence'][0]['wrongResult'], 'fail')

    def test_missing_archive_is_baseline_failure(self):
        result, reads = self.check(missing=True)
        self.assertFalse(result['proven'])
        self.assertEqual(result['evidence'][0]['wrongResult'], 'not-run')
        self.assertEqual(len(reads), 2)

    def test_failed_job_never_reaches_control(self):
        result, reads = self.check(state='failed')
        self.assertFalse(result['proven'])
        self.assertEqual(result['evidence'], [])
        self.assertEqual(reads, [])


class StoredEffectsTest(unittest.TestCase):
    def test_multiline_goal_summary_stays_one_sql_row(self):
        changed = []
        wanted = 'Desired Outcome: Synthetic moved goal tag\nStatus: active\nPriority: 4'

        def sql(query):
            if query.startswith('UPDATE app.memory_entities'):
                changed.append(True)
                return []
            self.assertIn("encode(convert_to(e.summary,'UTF8'),'hex')", query)
            return ['wrong'.encode().hex() if changed else wanted.encode().hex()]

        client = type('Client', (), {'call': lambda *a: (200, {})})()
        with patch.object(jobs.fixtures, 'core_uuid', return_value='tag'), \
                patch.object(jobs.rows, '_plant_goal', return_value=('goal', '')), \
                patch.object(jobs.core, 'job_runs', return_value=[]), \
                patch.object(jobs.core, 'wait_job', return_value={'state': 'completed'}):
            self.assertTrue(jobs.goals_pair(client, {'sql': sql})['proven'])

    def test_sweep_cannot_claim_an_earlier_beat(self):
        queries = []

        def sql(query):
            queries.append(query)
            if query.startswith('SELECT id FROM moss_queue.jobs'):
                return ['earlier-beat']
            if query.startswith('SELECT count(*)'):
                return ['0']
            return []

        with patch.object(jobs.fixtures, '_owner_id', return_value='owner'), \
                patch.object(jobs.fixtures, '_start_host_job'), \
                patch.object(jobs.core, 'job_runs', return_value=[]), \
                patch.object(jobs.core, 'wait_job', return_value={'state': 'completed'}):
            result = jobs.heartbeat_sweep_pair(None, {'sql': sql})
        self.assertFalse(result['proven'])
        self.assertTrue(any("id NOT IN ('earlier-beat')" in q for q in queries))
        self.assertFalse(any(q.startswith('DELETE FROM moss_queue.jobs') for q in queries))


if __name__ == '__main__':
    unittest.main()
