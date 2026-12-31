"""Runs a test in a session of its own: a temporary home, message bus and key
store, so nothing of the person running it is touched."""
import os, shutil, subprocess, sys, tempfile


def own_session():
    """Returns inside the session. Outside it, runs the script there and exits."""
    if "DENLOMAIL_TEST_FOLDER" in os.environ:
        return os.environ["DENLOMAIL_TEST_FOLDER"]
    folder = tempfile.mkdtemp(prefix="denlomail-test-", dir=os.environ.get("TMPDIR"))
    env = dict(os.environ, DENLOMAIL_TEST_FOLDER=folder, REAL_HOME=os.environ["HOME"], HOME=folder, XDG_DATA_HOME=f"{folder}/data",
               XDG_CONFIG_HOME=f"{folder}/config", XDG_CACHE_HOME=f"{folder}/cache", XDG_RUNTIME_DIR=f"{folder}/run", DENLOMAIL_DATA=f"{folder}/mail")
    for variable in ("DBUS_SESSION_BUS_ADDRESS", "GNOME_KEYRING_CONTROL", "SSH_AUTH_SOCK", "DISPLAY", "WAYLAND_DISPLAY"):
        env.pop(variable, None)
    os.mkdir(f"{folder}/run", 0o700)
    try:
        sys.exit(subprocess.run(["dbus-run-session", "--", sys.executable, *sys.argv], env=env).returncode)
    finally:
        # The desktop's file portal puts a mount there. Never delete through it.
        subprocess.run(["fusermount3", "-uz", f"{folder}/run/doc"], stderr=subprocess.DEVNULL)
        shutil.rmtree(folder, ignore_errors=True)


def key_store():
    keys = subprocess.Popen(["gnome-keyring-daemon", "--foreground", "--unlock", "--components=secrets"],
                            stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    keys.stdin.write(b"test")
    keys.stdin.close()
    return keys
