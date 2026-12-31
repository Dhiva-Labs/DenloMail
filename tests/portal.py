#!/usr/bin/env python3
"""Asks a desktop portal of its own for the key that the Snap's passwords are
locked with, twice. Needs xdg-desktop-portal and GNOME Keyring.

tests/portal.py <test program of the core>"""
import os, subprocess, sys

import session

# It decides which key store the portal asks.
os.environ["XDG_CURRENT_DESKTOP"] = "GNOME"
session.own_session()
keys = session.key_store()
# The portal looks for the key store only when it starts itself.
subprocess.run(["gdbus", "wait", "--session", "--timeout", "20", "org.freedesktop.secrets"], check=True)
try:
    done = subprocess.run([sys.argv[1], "--ignored", "--exact", "--nocapture",
                           "sandbox::portal::tests::the_desktop_gives_the_same_key_again"], timeout=60)
finally:
    keys.kill()
sys.exit(done.returncode)
