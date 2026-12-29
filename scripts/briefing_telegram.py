"""Foreground Telegram pilot for public news only. Use a dedicated private bot."""
import argparse
import fcntl
from getpass import getpass, GetPassWarning
from http.client import HTTPSConnection, HTTPException
import json
from pathlib import Path
import re
import time
import warnings

from briefing_job import news_allowed, research_topics
from briefing_message import format_briefing


def telegram(token, method, payload):
    connection = HTTPSConnection("api.telegram.org", timeout=20)
    try:
        connection.request("POST", f"/bot{token}/{method}", json.dumps(payload),
                           {"Content-Type": "application/json"})
        response = connection.getresponse()
        if response.status != 200:
            raise ValueError("Telegram request failed")
        data = json.loads(response.read(2 * 1024 * 1024))
        if not isinstance(data, dict) or data.get("ok") is not True or "result" not in data:
            raise ValueError("Invalid Telegram response")
        return data["result"]
    finally:
        connection.close()


def authorized(message, account, now):
    if not isinstance(message, dict) or message.get("text") != "/briefing":
        return False
    if any(key in message for key in (
        "forward_origin", "forward_date", "sender_chat", "via_bot", "business_connection_id",
        "reply_to_message", "external_reply", "is_automatic_forward", "message_thread_id",
    )):
        return False
    sender, chat, date = message.get("from"), message.get("chat"), message.get("date")
    return (isinstance(sender, dict) and sender.get("is_bot") is False
            and isinstance(chat, dict) and chat.get("type") == "private"
            and type(sender.get("id")) is int and type(chat.get("id")) is int
            and sender["id"] == account == chat["id"]
            and type(date) is int and 0 <= now - date <= 90)


def listen(account, call, allowed, research=research_topics):
    # Discard the dedicated bot's backlog on every start, including interrupted sends.
    offset = -1
    while allowed():
        updates = call("getUpdates", {"offset": offset, "timeout": 0 if offset < 0 else 10,
                                     "allowed_updates": ["message"], "limit": 1})
        if not isinstance(updates, list) or len(updates) > 1:
            raise ValueError("Invalid update batch")
        initial = offset < 0
        if initial:
            print("Ready for private /briefing requests. Press Control-C to stop.", flush=True)
        if not updates:
            if initial:
                offset = 0
            continue
        update = updates[0]
        if not isinstance(update, dict) or type(update.get("update_id")) is not int:
            raise ValueError("Invalid update")
        if update["update_id"] < offset:
            continue
        offset = update["update_id"] + 1
        if initial or not authorized(update.get("message"), account, int(time.time())):
            continue
        if not allowed():
            return
        results = research(lambda: not allowed())
        if not allowed():
            return
        call("sendMessage", {"chat_id": account, "text": format_briefing(results),
                             "link_preview_options": {"is_disabled": True}, "protect_content": True})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", type=Path, required=True, help="Existing Hover profile")
    parser.add_argument("--account", required=True, type=int, help="Your numeric Telegram user ID")
    args = parser.parse_args()
    folder = args.profile.resolve(strict=True) / "morning"
    if not 0 < args.account < 2**52 or folder.is_symlink() or not folder.is_dir():
        parser.error("Use a positive Telegram user ID and a configured briefing profile")
    if not news_allowed(folder):
        parser.error("Check saved preferences and Device only mode")
    schedule_path = folder / "schedule.json"
    if schedule_path.is_symlink() or not schedule_path.is_file():
        parser.error("Set up the Hermes briefing first")
    with schedule_path.open("rb") as schedule:
        fcntl.flock(schedule, fcntl.LOCK_EX | fcntl.LOCK_NB)
        with warnings.catch_warnings():
            warnings.simplefilter("error", GetPassWarning)
            token = getpass("Dedicated Telegram bot token (hidden): ")
        if not re.fullmatch(r"[0-9]+:[A-Za-z0-9_-]+", token):
            parser.error("Invalid bot token")
        listen(args.account, lambda method, payload: telegram(token, method, payload),
               lambda: news_allowed(folder))


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        pass
    except (OSError, HTTPException, ValueError, EOFError, GetPassWarning):
        raise SystemExit("Listener stopped. Check bot credentials, exclusive polling and connectivity.") from None
