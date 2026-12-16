"""Packaging boundary tests. These fixtures are not native app or DB startup proof."""
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

from linux_runtime import dependencies, stage_runtime
from uninstall import uninstall


def load_stage():
    spec = importlib.util.spec_from_file_location("stage_install", Path(__file__).with_name("stage-install.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.stage


class InstallTests(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory(prefix="moss-package-")
        self.addCleanup(self.scratch.cleanup)
        self.root = Path(self.scratch.name)
        self.install = self.root / "install with spaces"
        self.install.mkdir()

    def inventory(self, names):
        files = {name: hashlib.sha256((self.install / name).read_bytes()).hexdigest() for name in names}
        (self.install / "install-manifest.json").write_text(json.dumps({"format": 1, "files": files}))

    def test_version_switch_retains_old_programs_and_keeps_data_apart(self):
        spec = importlib.util.spec_from_file_location("install_version", Path(__file__).with_name("install-version.py"))
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        staged = self.root / "staged"
        staged.mkdir()
        for name in ("moss-app", "moss-server", "moss-db", "moss-launcher"):
            (staged / name).write_bytes(b"old program")
        programs = self.root / "programs"
        old = module.install_version(staged, programs, "7.0.0")
        (staged / "moss-server").write_bytes(b"new server")
        new = module.install_version(staged, programs, "7.1.0")
        self.assertEqual((programs / "current").read_text().strip(), "7.1.0")
        self.assertEqual((old / "moss-server").read_bytes(), b"old program")
        self.assertEqual((new / "moss-server").read_bytes(), b"new server")
        self.assertFalse((programs / "servers").exists())
        self.assertEqual((programs / "moss-launcher").read_bytes(), b"old program")
        for bad in ("../data", "7.1.0"):
            with self.assertRaises(ValueError):
                module.install_version(staged, programs, bad)
            self.assertEqual((programs / "current").read_text().strip(), "7.1.0")

    def test_uninstall_retains_instances_inside_and_outside_install(self):
        for folder in (self.install / "servers/default", self.root / "data/servers/default"):
            folder.mkdir(parents=True)
            (folder / "keep").write_bytes(b"user instance")
        (self.install / "moss-server").write_bytes(b"program")
        (self.install / "moss-update").write_bytes(b"updater")
        (self.install / "web").mkdir()
        (self.install / "web/index.html").write_bytes(b"page")
        (self.install / "web/user-note").write_bytes(b"keep this too")
        self.inventory(["moss-server", "moss-update", "web/index.html"])
        self.assertEqual(len(uninstall(self.install)), 3)
        for file in (self.install / "servers/default/keep", self.root / "data/servers/default/keep"):
            self.assertEqual(file.read_bytes(), b"user instance")
        self.assertEqual((self.install / "web/user-note").read_bytes(), b"keep this too")
        self.assertFalse((self.install / "moss-server").exists())
        self.assertFalse((self.install / "moss-update").exists())

    def test_changed_file_refuses_before_removing_anything(self):
        for name in ("moss-server", "moss-db", "moss-launcher"):
            (self.install / name).write_bytes(b"program")
        self.inventory(["moss-server", "moss-db"])
        (self.install / "moss-db").write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "changed"):
            uninstall(self.install)
        self.assertTrue((self.install / "moss-server").exists())

    def test_uninstall_accepts_retained_update_build_metadata(self):
        # Downloaded updates require build.json, including candidates kept after rollback.
        (self.install / "moss-server").write_bytes(b"program")
        metadata = self.install / "build.json"
        metadata.write_text(json.dumps({"version": "7.1.0", "os": "linux", "arch": "x86_64"}))
        self.inventory(["moss-server", "build.json"])
        self.assertEqual(uninstall(self.install, validate_only=True), ["moss-server", "build.json"])
        self.assertTrue(metadata.exists(), "Preflight must not remove retained update files")
        original = metadata.read_bytes()
        metadata.write_bytes(b"changed metadata")
        with self.assertRaisesRegex(ValueError, "Install file changed"):
            uninstall(self.install)
        self.assertTrue((self.install / "moss-server").exists())
        metadata.write_bytes(original)
        self.assertEqual(uninstall(self.install), ["moss-server", "build.json"])
        self.assertFalse(metadata.exists())

    def test_redirected_directory_refuses_without_touching_target(self):
        (self.install / "web").mkdir()
        (self.install / "web/index.html").write_bytes(b"page")
        self.inventory(["web/index.html"])
        (self.install / "web").rename(self.root / "saved-web")
        (self.install / "web").symlink_to(self.root / "saved-web", target_is_directory=True)
        with self.assertRaisesRegex(ValueError, "symbolic link"):
            uninstall(self.install)
        self.assertEqual((self.root / "saved-web/index.html").read_bytes(), b"page")

    def test_manifest_cannot_inventory_instance_or_parent_paths(self):
        for name in ("servers/default/keep", "../keep", "/tmp/keep"):
            (self.install / "install-manifest.json").write_text(json.dumps({"format": 1, "files": {name: ""}}))
            with self.assertRaisesRegex(ValueError, "outside"):
                uninstall(self.install)

    def test_running_real_executable_refuses(self):
        shutil.copy2("/bin/sleep", self.install / "moss-server")
        self.inventory(["moss-server"])
        process = subprocess.Popen([str(self.install / "moss-server"), "30"])
        try:
            with self.assertRaisesRegex(ValueError, "Quit Moss"):
                uninstall(self.install)
        finally:
            process.terminate()
            process.wait(timeout=5)
        uninstall(self.install)
        self.assertFalse(self.install.exists())

    def test_running_nondumpable_supervisor_refuses(self):
        source = self.root / "protected.c"
        source.write_text('#include <sys/prctl.h>\n#include <unistd.h>\n#include <stdio.h>\nint main(void) { if (prctl(PR_SET_DUMPABLE, 0)) return 1; puts("ready"); fflush(stdout); pause(); return 0; }')
        program = self.install / "moss-db"
        subprocess.run(["cc", str(source), "-o", str(program)], check=True)
        self.inventory(["moss-db"])
        process = subprocess.Popen([str(program)], stdout=subprocess.PIPE)
        try:
            self.assertEqual(process.stdout.readline(), b"ready\n")
            with self.assertRaises(PermissionError):
                (Path("/proc") / str(process.pid) / "exe").resolve(strict=True)
            with self.assertRaisesRegex(ValueError, "Quit Moss"):
                uninstall(self.install)
            self.assertTrue(program.exists())
        finally:
            process.terminate()
            process.wait(timeout=5)
            process.stdout.close()

    def test_stage_rejects_escaping_postgres_link_atomically(self):
        dist = self.root / "dist"
        pg = self.root / "pg"
        for name in ("moss-app", "moss-server", "moss-db", "moss-launcher"):
            dist.mkdir(exist_ok=True)
            shutil.copy2("/bin/true", dist / name)
        (dist / "web").mkdir()
        (dist / "web/index.html").write_text("page")
        for name in ("bin/postgres", "bin/initdb", "bin/pg_ctl", "bin/pg_dump", "bin/pg_restore", "share/postgresql/extension/vector.control", "lib/postgresql/vector.so", "lib/postgresql/moss_nodump.so"):
            file = pg / name
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text("fixture")
        (pg / "escape").symlink_to(dist / "moss-db")
        target = self.root / "new-stage"
        with self.assertRaisesRegex(ValueError, "link outside"):
            load_stage()(dist, pg, target)
        self.assertFalse(target.exists())
        self.assertEqual(list(self.root.glob(".moss-stage-*")), [])

    def test_stage_inventories_the_explicit_updater_and_refuses_a_missing_one(self):
        dist, pg = self.root / "dist", self.root / "pg"
        dist.mkdir()
        for name in ("moss-app", "moss-server", "moss-db", "moss-launcher"):
            shutil.copy2("/bin/true", dist / name)
        (dist / "web").mkdir()
        (dist / "web/index.html").write_text("page")
        for name in ("bin/postgres", "bin/initdb", "bin/pg_ctl", "bin/pg_dump", "bin/pg_restore",
                     "share/postgresql/extension/vector.control", "lib/postgresql/vector.so",
                     "lib/postgresql/moss_nodump.so"):
            file = pg / name
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text("fixture")
        updater = self.root / "moss-update"
        target = self.root / "new-stage"
        with self.assertRaisesRegex(ValueError, "Missing executable: moss-update"):
            load_stage()(dist, pg, target, updater=updater)
        self.assertFalse(target.exists())
        shutil.copy2("/bin/true", updater)
        load_stage()(dist, pg, target, updater=updater)
        self.assertEqual((target / "moss-update").read_bytes(), updater.read_bytes())
        self.assertTrue((target / "source.pack").is_file())
        manifest = json.loads((target / "install-manifest.json").read_text())
        self.assertEqual(manifest["files"]["moss-update"], hashlib.sha256(updater.read_bytes()).hexdigest())
        self.assertEqual(
            manifest["files"]["source.pack"],
            hashlib.sha256((target / "source.pack").read_bytes()).hexdigest(),
        )

    def test_stage_refuses_each_missing_backup_tool(self):
        dist, pg = self.root / "dist", self.root / "pg"
        dist.mkdir()
        for name in ("moss-app", "moss-server", "moss-db", "moss-launcher"):
            shutil.copy2("/bin/true", dist / name)
        (dist / "web").mkdir()
        (dist / "web/index.html").write_text("page")
        for name in ("bin/postgres", "bin/initdb", "bin/pg_ctl", "bin/pg_dump", "bin/pg_restore",
                     "share/postgresql/extension/vector.control", "lib/postgresql/vector.so",
                     "lib/postgresql/moss_nodump.so"):
            file = pg / name
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text("fixture")
        for name in ("pg_dump", "pg_restore"):
            with self.subTest(tool=name):
                target = self.root / f"new-stage-{name}"
                (pg / "bin" / name).unlink()
                with self.assertRaisesRegex(ValueError, f"bin/{name}"):
                    load_stage()(dist, pg, target)
                self.assertFalse(target.exists())
                (pg / "bin" / name).write_text("fixture")

    def test_runtime_executes_real_openssl_with_its_configuration(self):
        for name in ("moss-app", "moss-server", "moss-db", "moss-launcher"):
            shutil.copy2("/bin/true", self.install / name)
        (self.install / "postgres").mkdir()
        stage_runtime(self.install, Path("/usr/bin/openssl"), Path("/etc/ssl/certs/ca-certificates.crt"))
        result = subprocess.run([str(self.install / "moss-run"), "openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=Moss test", "-days", "1", "-keyout", str(self.root / "key.pem"), "-out", str(self.root / "cert.pem")], capture_output=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(b"BEGIN CERTIFICATE", (self.root / "cert.pem").read_bytes())
        self.assertTrue((self.install / "runtime/lib/libcrypto.so.3").exists())
        mixed = self.root / "mixed.pem"
        mixed.write_bytes((self.root / "cert.pem").read_bytes() + (self.root / "key.pem").read_bytes())
        unsafe = self.root / "unsafe"
        unsafe.mkdir()
        for name in ("moss-app", "moss-server", "moss-db", "moss-launcher"):
            shutil.copy2("/bin/true", unsafe / name)
        (unsafe / "postgres").mkdir()
        with self.assertRaisesRegex(ValueError, "public certificate bundle"):
            stage_runtime(unsafe, Path("/usr/bin/openssl"), mixed)

    def test_missing_library_is_not_a_successful_closure(self):
        source = self.root / "probe.c"
        source.write_text("int probe(void) { return 0; }")
        library = self.root / "libmissing_moss.so"
        subprocess.run(["cc", "-shared", "-fPIC", str(source), "-o", str(library)], check=True)
        source.write_text("extern int probe(void); int main(void) { return probe(); }")
        program = self.root / "probe"
        subprocess.run(["cc", str(source), "-L" + str(self.root), "-lmissing_moss", "-Wl,-rpath," + str(self.root), "-o", str(program)], check=True)
        self.assertIn(library, dependencies(program))
        library.unlink()
        with self.assertRaisesRegex(ValueError, "Unresolved"):
            dependencies(program)

    def test_launcher_runs_app_and_children_with_bundled_environment(self):
        source = self.root / "environment.c"
        source.write_text('#include <stdio.h>\n#include <stdlib.h>\nint main(int argc, char **argv) { puts(getenv("LD_LIBRARY_PATH")); puts(getenv("OPENSSL_CONF")); for (int i=1; i<argc; ++i) puts(argv[i]); return 0; }')
        subprocess.run(["cc", str(source), "-o", str(self.install / "moss-app")], check=True)
        for name in ("moss-server", "moss-db", "moss-launcher"):
            shutil.copy2(self.install / "moss-app", self.install / name)
        (self.install / "postgres").mkdir()
        stage_runtime(self.install, Path("/usr/bin/openssl"), Path("/etc/ssl/certs/ca-certificates.crt"))
        for name in ("moss-app", "moss-server", "moss-db", "moss-launcher"):
            result = subprocess.run([str(self.install / "moss-run"), name, "--data", "folder with spaces", "$literal"], text=True, capture_output=True, check=True)
            self.assertEqual(result.stdout.splitlines(), [
                f"{self.install}/runtime/lib:{self.install}/postgres/lib",
                f"{self.install}/runtime/ssl/openssl.cnf",
                "--data", "folder with spaces", "$literal"])

    def test_postgres_style_plugin_finds_its_bundled_library(self):
        source = self.root / "plugin.c"
        source.write_text("int probe(void) { return 0; }")
        library = self.root / "libmoss_package_probe.so"
        subprocess.run(["cc", "-shared", "-fPIC", str(source), "-o", str(library)], check=True)
        source.write_text("extern int probe(void); int main(void) { return probe(); }")
        program = self.root / "probe"
        subprocess.run(["cc", str(source), "-L" + str(self.root), "-lmoss_package_probe", "-o", str(program)], check=True)
        with self.assertRaisesRegex(ValueError, "Unresolved"):
            dependencies(program)
        self.assertIn(library, dependencies(program, self.root))

    def test_desktop_runtime_inventories_fixed_helpers_and_selects_resources(self):
        source = self.root / "desktop-environment.c"
        variables = ["GIO_MODULE_DIR", "GSETTINGS_SCHEMA_DIR", "FONTCONFIG_FILE",
                     "LIBGL_DRIVERS_PATH", "__EGL_VENDOR_LIBRARY_FILENAMES"]
        source.write_text('#include <stdio.h>\n#include <stdlib.h>\nint main(void) {\n' +
                          ''.join(f'puts(getenv("{name}"));\n' for name in variables) + 'return 0; }')
        subprocess.run(["cc", str(source), "-o", str(self.install / "moss-app")], check=True)
        for name in ("moss-server", "moss-db", "moss-launcher"):
            shutil.copy2("/bin/true", self.install / name)
        (self.install / "postgres").mkdir()
        stage_runtime(self.install, Path("/usr/bin/openssl"),
                      Path("/etc/ssl/certs/ca-certificates.crt"), desktop=True)
        runtime = self.install / "runtime"
        closure = json.loads((runtime / "closure.json").read_text())
        self.assertEqual(closure["scope"], "linux-desktop-root")
        self.assertEqual(len(closure["target_root_files"]), 4)
        for absolute in closure["target_root_files"]:
            helper = runtime / "rootfs" / absolute.lstrip("/")
            self.assertTrue(helper.is_file())
            for dependency in dependencies(helper, runtime / "lib"):
                self.assertTrue((runtime / "lib" / dependency.name).is_file())
        result = subprocess.run([str(self.install / "moss-run"), "moss-app"],
                                check=True, capture_output=True, text=True)
        self.assertEqual(result.stdout.splitlines(), [str(runtime / name) for name in (
            "lib/gio/modules", "share/glib-2.0/schemas", "etc/fonts.conf", "lib/dri",
            "share/glvnd/egl_vendor.d/50_mesa.json")])
        self.assertTrue((runtime / "share/fonts/DejaVuSans.ttf").is_file())
        self.assertTrue((runtime / "lib/gio/modules/giomodule.cache").is_file())
        self.assertTrue((runtime / "share/glib-2.0/schemas/gschemas.compiled").is_file())

    def test_macos_stage_omits_linux_only_confine_helper(self):
        stage = load_stage()
        dist = self.root / "dist"
        pg = self.root / "pg"
        (dist / "web").mkdir(parents=True)
        (dist / "web/index.html").write_text("<title>Moss</title>\n")
        for name in ("moss-app", "moss-server", "moss-db", "moss-launcher", "moss-runner", "moss-tool-gateway"):
            p = dist / name
            p.write_bytes(b"#!/bin/sh\n")
            p.chmod(0o755)
        for name in ("postgres", "initdb", "pg_ctl", "pg_dump", "pg_restore"):
            p = pg / "bin" / name
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_bytes(b"#!/bin/sh\n")
            p.chmod(0o755)
        (pg / "share/postgresql/extension").mkdir(parents=True)
        (pg / "share/postgresql/extension/vector.control").write_text("comment='fake'\n")
        (pg / "lib/postgresql").mkdir(parents=True)
        (pg / "lib/postgresql/vector.dylib").write_bytes(b"dylib")
        (pg / "lib/postgresql/moss_nodump.dylib").write_bytes(b"dylib")
        out_mac = self.root / "staged-mac"
        stage(dist, pg, out_mac, macos=True)
        self.assertTrue((out_mac / "moss-runner").is_file())
        self.assertTrue((out_mac / "moss-tool-gateway").is_file())
        self.assertFalse((out_mac / "moss-confine").exists())
        # Linux staging still requires moss-confine when chat programs are present.
        with self.assertRaisesRegex(ValueError, "moss-confine"):
            stage(dist, pg, self.root / "staged-linux", macos=False)


if __name__ == "__main__":
    unittest.main()
