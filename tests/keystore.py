#!/usr/bin/env python3
"""Runs one compiled test program with a key store of its own:
tests/keystore.py target/debug/deps/lightmail_core-..."""
import subprocess, sys, time

from session import key_store, own_session

own_session()
keys = key_store()
time.sleep(0.5)
try:
    sys.exit(subprocess.run([sys.argv[1], "--ignored", "keeps_secrets"]).returncode)
finally:
    keys.kill()
