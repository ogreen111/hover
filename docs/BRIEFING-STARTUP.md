# Optional Telegram briefing startup on macOS

The [foreground listener](HERMES-ROADMAP.md) still works without installation. To start it automatically, use the Mac account that runs Hover. The LaunchAgent starts immediately and at GUI login. It cannot answer before login or while the Mac sleeps.

## Install

First verify the foreground listener with your configured briefing profile, public news enabled, Device only off and a dedicated bot. Stop the foreground listener with Control-C before installing. Only one process should poll the bot.

From the repository root, build the helper once with the Xcode Command Line Tools. Use a trusted checkout and keep the helper, checkout, profile and briefing Python environment accessible at login.

```sh
helper="$HOME/Library/Application Support/Hover/briefing-keychain"
mkdir -p "$(dirname "$helper")"
swiftc scripts/briefing_keychain.swift -o "$helper"
```

Replace 123456789 with your own numeric Telegram user ID, distinct from the bot ID. Run without sudo in a terminal.

```sh
profile="${HOVER_DATA_DIR:-$HOME/Library/Application Support/ReflexDesk}"
python="$HOME/.local/share/hover-briefing/venv/bin/python"
"$python" -B scripts/briefing_startup.py install --profile "$profile" --account 123456789
```

Enter the dedicated bot token only at the hidden prompt. The helper receives it through a pipe and creates or updates a generic password under service `local.hover.briefing.telegram.bot` and your numeric account. macOS may prompt for Keychain access. The listener reads it through the same helper. Keep the helper private and trusted. Other processes running as you could invoke it too.

The file `~/Library/LaunchAgents/local.hover.briefing.telegram.plist` contains absolute paths, your account ID and `--keychain`. The installer never places the token in arguments, environment variables, logs or the plist. If startup fails after enrollment, the Keychain item remains.

## Verify and remove

Send a fresh private `/briefing` after startup. Each restart discards queued requests. To inspect the job, run `launchctl print "gui/$(id -u)/local.hover.briefing.telegram"`. Failed exits trigger a restart with a 60-second launch throttle. A clean exit leaves the listener stopped. If failures persist, remove the agent and check profile settings, Keychain access, connectivity and competing listeners.

```sh
"$HOME/.local/share/hover-briefing/venv/bin/python" -B scripts/briefing_startup.py remove
```

Removal stops the job and removes the login plist. It preserves briefing preferences, the helper and the password. To forget the token, delete the matching service and account in Keychain Access. To change paths or rotate credentials, remove and reinstall.
