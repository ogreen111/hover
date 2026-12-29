"""Opt in to running the Telegram briefing listener at macOS login."""

import argparse
from getpass import GetPassWarning, getpass
import os
from pathlib import Path
import plistlib
import re
import subprocess
import sys
import warnings

LABEL = "local.hover.briefing.telegram"
PLIST = Path.home() / "Library/LaunchAgents" / f"{LABEL}.plist"
HELPER = Path.home() / "Library/Application Support/Hover/briefing-keychain"
LAUNCHCTL = "/bin/launchctl"
LISTENER = Path(__file__).resolve().with_name("briefing_telegram.py")


def check_account(account):
    if type(account) is not int or not 0 < account < 2**52:
        raise ValueError("Use a positive numeric Telegram user ID.")


def check_token(token):
    if not re.fullmatch(rb"[0-9]+:[A-Za-z0-9_-]+", token):
        raise ValueError("Invalid briefing bot token.")


def keychain(action, account, data=b""):
    result = subprocess.run([HELPER, action, str(account)], input=data, capture_output=True)
    if result.returncode:
        raise ValueError("Check the briefing Keychain item and access permissions.")
    return result.stdout


def read_token(account: int) -> str:
    check_account(account)
    data = keychain("read", account)
    check_token(data)
    return data.decode("ascii")


def install(profile, account):
    check_account(account)
    profile = profile.expanduser().resolve(strict=True)
    folder = profile / "morning"
    schedule = folder / "schedule.json"
    if folder.is_symlink() or schedule.is_symlink() or not schedule.is_file():
        raise ValueError("Configure the briefing profile first.")
    if PLIST.exists() or PLIST.is_symlink():
        raise ValueError("Remove the existing briefing LaunchAgent first.")
    if not os.access(HELPER, os.X_OK):
        raise ValueError("Build the briefing Keychain helper first.")
    job = plistlib.dumps({
        "Label": LABEL,
        "ProgramArguments": [sys.executable, "-B", str(LISTENER), "--profile", str(profile),
                             "--account", str(account), "--keychain"],
        "RunAtLoad": True,
        "KeepAlive": {"SuccessfulExit": False},
        "ThrottleInterval": 60,
    })
    with warnings.catch_warnings():
        warnings.simplefilter("error", GetPassWarning)
        token = getpass("Dedicated Telegram bot token (hidden): ").encode()
    check_token(token)
    keychain("store", account, token)
    PLIST.parent.mkdir(parents=True, exist_ok=True)
    stream = PLIST.open("xb")
    try:
        with stream:
            stream.write(job)
        result = subprocess.run([LAUNCHCTL, "bootstrap", f"gui/{os.getuid()}", PLIST])
        if result.returncode:
            raise ValueError("Could not start the briefing LaunchAgent.")
    except BaseException:
        PLIST.unlink()
        raise


def remove():
    if not PLIST.exists():
        return
    result = subprocess.run([LAUNCHCTL, "bootout", f"gui/{os.getuid()}/{LABEL}"])
    # launchctl returns 113 when the service is already absent from the domain.
    if result.returncode not in (0, 113):
        raise ValueError("Could not stop the briefing LaunchAgent. Plist retained.")
    PLIST.unlink()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    setup = commands.add_parser("install")
    setup.add_argument("--profile", required=True, type=Path)
    setup.add_argument("--account", required=True, type=int)
    commands.add_parser("remove")
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("Startup requires macOS.")
    try:
        if args.command == "install":
            install(args.profile, args.account)
        else:
            remove()
    except UnicodeError:
        parser.error("Invalid input encoding.")
    except ValueError as error:
        parser.error(str(error))
    except (OSError, EOFError, GetPassWarning):
        parser.error("Check the terminal, helper, profile path and file permissions.")


if __name__ == "__main__":
    main()
