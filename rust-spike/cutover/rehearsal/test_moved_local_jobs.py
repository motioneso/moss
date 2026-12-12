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


if __name__ == '__main__':
    unittest.main()
