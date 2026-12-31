#!/usr/bin/env python3
"""Sees whether an installed package can keep a password: it saves a proxy with
one and then needs that password again.

tests/passwords.py <command-line program> <data folder> [file]

With "file", the password has to be in the encrypted file of the Snap."""
import os, pathlib, subprocess, sys

import proxies

program, data, in_file = sys.argv[1], pathlib.Path(sys.argv[2]), "file" in sys.argv[3:]
server = proxies.Socks()


def run(*args, password=None):
    env = {k: v for k, v in os.environ.items() if k != "DENLOMAIL_PROXY_PASSWORD"}
    if password is not None:
        env["DENLOMAIL_PROXY_PASSWORD"] = password
    done = subprocess.run([program, *args], env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=90)
    print(args, done.returncode, done.stdout.strip(), done.stderr.strip())
    return done


proxy = f"socks5://me@127.0.0.1:{server.port}"
assert run("proxy", proxy, password="wrong").returncode != 0, "a wrong password was taken"
assert run("proxy", proxy, password="for the proxy").returncode == 0
before = server.visits
assert run("proxy", proxy).returncode == 0, "the password wasn't kept"
assert server.visits > before, "the proxy wasn't asked again"
if in_file:
    secrets = data / "secrets"
    assert secrets.stat().st_mode & 0o077 == 0, "others may read the file"
    assert b"for the proxy" not in secrets.read_bytes(), "the file isn't encrypted"
assert run("proxy", "none").returncode == 0
print("passwords: all good")
