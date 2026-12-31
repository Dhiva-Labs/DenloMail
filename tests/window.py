#!/usr/bin/env python3
"""Uses the real window with a mouse and a keyboard on a screen of its own, and
says how much memory and processor time that takes. Needs no mail server.

tests/window.py <data folder> <folder for pictures> [program]

The data folder holds a mail.db; it is copied and never changed. With
WINEPREFIX set, give "wine denlo-mail.exe" as the program.
"""
import os, pathlib, shutil, subprocess, sys, tempfile, time

from screen import Screen, cpu, memory

ROOT = pathlib.Path(__file__).resolve().parent.parent
data, out = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
program = sys.argv[3:] or [str(ROOT / "target/release/denlo-mail")]
wine = "WINEPREFIX" in os.environ
own = pathlib.Path(tempfile.mkdtemp(prefix="denlomail-window-"))
shutil.copytree(data, own / "mail")
out.mkdir(parents=True, exist_ok=True)

screen = Screen(1440, 900)
begun = time.monotonic()
app = screen.run(program, DENLOMAIL_DATA=("Z:" if wine else "") + str(own / "mail"), XDG_RUNTIME_DIR=str(own))
try:
    screen.wait_for((300, 200, 300, 500), 40)
    print(f"first picture after {time.monotonic() - begun:.2f} s")
    time.sleep(2.5)
    pid = app.pid
    if wine:
        # Wine loses track of a window that others move. It has a title bar there.
        screen.x.XMoveResizeWindow = lambda *_: 0
        screen.shift = (4, 30)
        found = subprocess.run(["pgrep", "-f", "denlo-mail.exe"], capture_output=True, text=True).stdout.split()
        pid = max(map(int, found), key=lambda p: memory(p)["pss"])
    screen.focus()
    time.sleep(1)

    def do(name, act, area):
        """Does something, and expects this part of the window to change."""
        before, used = screen.colours(*area), cpu(pid)
        act()
        time.sleep(1)
        screen.picture(out / f"{name}.png")
        assert screen.colours(*area) != before, f"nothing happened: {name}"
        assert app.poll() is None, f"the app ended: {name}"
        print(f"{name}: {cpu(pid) - used:.2f} s of processor time")

    mail, menu, title = (700, 60, 600, 500), (820, 60, 200, 150), (300, 100, 300, 400)
    do("opens a mail", lambda: screen.click(440, 620), mail)
    do("shows its labels", lambda: screen.click(815, 28), menu)
    screen.key("Escape")
    time.sleep(0.4)
    do("finds mail", lambda: (screen.key("k", "Control"), screen.type("budget")), title)
    screen.key("Escape")
    time.sleep(0.4)
    do("writes", lambda: (screen.click(114, 94), time.sleep(0.6), screen.type("sam@example.com")), mail)
    time.sleep(1)
    used = cpu(pid)
    time.sleep(4)
    # Under Wine every window of this kind is woken all the time, even an empty one.
    rest = cpu(pid) - used
    assert wine or rest < 0.2, f"it doesn't rest: {rest:.2f} s in 4 s"
    print(f"at rest: {rest:.2f} s in 4 s; memory: {memory(pid)['pss']:.0f} MB")
finally:
    app.terminate()
    time.sleep(0.5)
    screen.close()
    shutil.rmtree(own, ignore_errors=True)
