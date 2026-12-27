"""The chat rehearsal must use the socket selected by the running database."""
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import phase8_rehearsal_guest as guest


class AdminSocketTest(unittest.TestCase):
    def test_uses_postmasters_selected_socket_and_port(self):
        with tempfile.TemporaryDirectory() as tmp:
            dest = Path(tmp)
            db = dest / "database/db"
            db.mkdir(parents=True)
            (db / "pg_hba.conf").write_text("local   all   moss_admin   trust\n")
            socket = dest / "short"
            (db / "postmaster.pid").write_text(f"123\n{db}\n1000\n5544\n{socket}\n")
            with patch.object(guest.subprocess, "run") as run:
                run.return_value.returncode = 0
                run.return_value.stdout = "1\n"
                self.assertEqual(guest.admin_psql(dest)("select 1"), ["1"])
            env = run.call_args.kwargs["env"]
            self.assertEqual(env["PGHOST"], str(socket))
            self.assertEqual(env["PGPORT"], "5544")
