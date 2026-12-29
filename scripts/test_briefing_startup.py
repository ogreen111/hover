import os
from pathlib import Path
import plistlib
import tempfile
import unittest
from unittest.mock import patch

import briefing_startup as startup

TOKEN = "123:fixture_only-456"


class StartupTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.profile = self.root / "profile with spaces"
        (self.profile / "morning").mkdir(parents=True)
        (self.profile / "morning/schedule.json").write_text("{}")
        self.plist = self.root / "LaunchAgents" / f"{startup.LABEL}.plist"
        self.helper = self.root / "helper"
        self.launch = self.root / "launchctl"
        self.log = self.root / "calls"
        self.executable(self.helper, """
case "$1" in
    store) test "$(cat)" = "123:fixture_only-456" ;;
    read) printf %s '123:fixture_only-456' ;;
    *) exit 1 ;;
esac
""")
        self.executable(self.launch, "exit 0")
        paths = patch.multiple(startup, PLIST=self.plist, HELPER=self.helper, LAUNCHCTL=self.launch)
        paths.start()
        self.addCleanup(paths.stop)
        prompt = patch.object(startup, "getpass", return_value=TOKEN)
        self.prompt = prompt.start()
        self.addCleanup(prompt.stop)

    def executable(self, path, body):
        path.write_text(f'#!/bin/sh\nprintf "%s\\n" "$@" >> "{self.log}"\n'
                        'if env | grep -q "123:fixture_only-456"; then exit 9; fi\n' + body)
        path.chmod(0o700)

    def test_install_read_and_remove(self):
        startup.install(self.profile / ".." / self.profile.name, 42)
        job = plistlib.loads(self.plist.read_bytes())
        self.assertEqual(job["Label"], startup.LABEL)
        self.assertEqual(job["ProgramArguments"], [
            startup.sys.executable, "-B", str(Path(__file__).resolve().with_name("briefing_telegram.py")),
            "--profile", str(self.profile.resolve()), "--account", "42", "--keychain"])
        self.assertTrue(job["RunAtLoad"])
        self.assertEqual(job["KeepAlive"], {"SuccessfulExit": False})
        self.assertGreater(job["ThrottleInterval"], 0)
        self.assertNotIn(TOKEN.encode(), self.plist.read_bytes())
        self.assertEqual(startup.read_token(42), TOKEN)
        with self.assertRaises(ValueError):
            startup.install(self.profile, 42)
        self.prompt.assert_called_once()
        startup.remove()
        startup.remove()
        self.assertFalse(self.plist.exists())
        domain = f"gui/{os.getuid()}"
        self.assertEqual(self.log.read_text().splitlines(), [
            "store", "42", "bootstrap", domain, str(self.plist),
            "read", "42", "bootout", f"{domain}/{startup.LABEL}"])

    def test_invalid_inputs(self):
        for account in (0, -1, 2**52, True, "42"):
            with self.assertRaises(ValueError):
                startup.install(self.profile, account)
            with self.assertRaises(ValueError):
                startup.read_token(account)
        with self.assertRaises(ValueError):
            startup.install(self.root, 42)
        self.prompt.assert_not_called()
        self.prompt.return_value = "invalid"
        with self.assertRaises(ValueError):
            startup.install(self.profile, 42)
        self.prompt.side_effect = startup.GetPassWarning
        with self.assertRaises(startup.GetPassWarning):
            startup.install(self.profile, 42)
        self.assertFalse(self.log.exists())

    def test_helper_errors_are_private(self):
        self.executable(self.helper, f"echo {TOKEN} >&2; echo {TOKEN}; exit 1")
        for operation in (lambda: startup.install(self.profile, 42), lambda: startup.read_token(42)):
            with self.assertRaises(ValueError) as failure:
                operation()
            self.assertNotIn(TOKEN, str(failure.exception))
        self.assertFalse(self.plist.exists())
        self.executable(self.helper, "echo invalid")
        with self.assertRaises(ValueError):
            startup.read_token(42)

    def test_failed_bootstrap_rolls_back_and_failed_bootout_preserves_file(self):
        self.executable(self.launch, "exit 1")
        with self.assertRaises(ValueError):
            startup.install(self.profile, 42)
        self.assertFalse(self.plist.exists())
        self.plist.touch()
        with self.assertRaises(ValueError):
            startup.remove()
        self.assertTrue(self.plist.exists())
        self.executable(self.launch, "exit 113")
        startup.remove()
        self.assertFalse(self.plist.exists())


if __name__ == "__main__":
    unittest.main()
