#!/usr/bin/env python3
"""Measures memory and speed with many mails. Run like end_to_end.py.

Uses a made-up IMAP server written here, because GreenMail is slow with many
mails. It only knows the few commands the app uses.
"""
import json, os, pathlib, random, re, shutil, socketserver, subprocess, sys, tempfile, threading, time

ROOT = pathlib.Path(__file__).resolve().parent.parent
BUILD = ROOT / "target" / "release"
COUNT = int(sys.argv[1]) if len(sys.argv) > 1 and sys.argv[1].isdigit() else 20000

if "DENLOMAIL_TEST_FOLDER" not in os.environ:
    folder = tempfile.mkdtemp(prefix="denlomail-mem-", dir=os.environ.get("TMPDIR"))
    env = dict(os.environ, DENLOMAIL_TEST_FOLDER=folder, HOME=folder, XDG_DATA_HOME=f"{folder}/data",
               XDG_CONFIG_HOME=f"{folder}/config", XDG_RUNTIME_DIR=f"{folder}/run", DENLOMAIL_DATA=f"{folder}/mail")
    for variable in ("DBUS_SESSION_BUS_ADDRESS", "GNOME_KEYRING_CONTROL", "DISPLAY", "WAYLAND_DISPLAY"):
        env.pop(variable, None)
    os.mkdir(f"{folder}/run", 0o700)
    try:
        sys.exit(subprocess.run(["dbus-run-session", "--", sys.executable, *sys.argv], env=env).returncode)
    finally:
        shutil.rmtree(folder)

random.seed(1)
WORDS = ["".join(random.choices("abcdefghijklmnoprstuvw", k=random.randint(3, 10))) for _ in range(30000)]


def mail(uid):
    r = random.Random(uid)
    body = "\r\n".join(" ".join(r.choices(WORDS, k=10)) for _ in range(r.choice([5, 20, 60, 200])))
    html = f"<html><style>{'p{margin:0}' * 200}</style><p>{body}</p></html>"
    return (f"From: Person {uid % 500} <p{uid % 500}@example.com>\r\nTo: me@example.com\r\nSubject: {' '.join(r.choices(WORDS, k=6))}\r\n"
            f"Message-ID: <{uid}@example.com>\r\nDate: Wed, 30 Dec 2026 10:{uid // 60 % 60:02}:{uid % 60:02} +0000\r\n"
            "MIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=x\r\n\r\n--x\r\n"
            f"Content-Type: text/plain; charset=utf-8\r\n\r\n{body}\r\n--x\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}\r\n--x--\r\n").encode()


SIZES = [0] + [len(mail(uid)) for uid in range(1, COUNT + 1)]


class Server(socketserver.StreamRequestHandler):
    wbufsize = 1 << 16

    def handle(self):
        say = lambda text: self.wfile.write(text.encode() + b"\r\n")
        say("* OK ready")
        self.wfile.flush()
        while line := self.rfile.readline().decode().strip():
            tag, _, command = line.partition(" ")
            verb = command.upper()
            if verb == "CAPABILITY":
                say("* CAPABILITY IMAP4rev1")
            elif verb.startswith("LIST"):
                say('* LIST () "/" "INBOX"')
            elif verb.startswith("EXAMINE"):
                say(f"* {COUNT} EXISTS\r\n* 0 RECENT\r\n* FLAGS (\\Seen)\r\n* OK [UIDVALIDITY 1] ok\r\n* OK [UIDNEXT {COUNT + 1}] ok")
            elif found := re.match(r"(UID )?FETCH (\S+) \(UID (FLAGS|INTERNALDATE)", verb):
                for part in found[2].split(","):
                    first, _, last = part.partition(":")
                    for uid in range(int(first), (COUNT if last == "*" else int(last or first)) + 1):
                        if found[3] == "FLAGS":
                            say(f"* {uid} FETCH (UID {uid} FLAGS (\\Seen) RFC822.SIZE {SIZES[uid]})")
                        else:
                            raw = mail(uid)
                            say(f'* {uid} FETCH (UID {uid} INTERNALDATE "30-Dec-2026 10:00:00 +0000" BODY[] {{{len(raw)}}}')
                            self.wfile.write(raw + b")\r\n")
            say(f"{tag} OK done")
            self.wfile.flush()


def run(*args, stdin=""):
    """Runs the program and returns its seconds, peak memory in MB and output."""
    start = time.monotonic()
    program = subprocess.Popen([BUILD / "denlo-mail-cli", *args], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    program.stdin.write(stdin)
    program.stdin.close()
    output = program.stdout.read()
    _, status, usage = os.wait4(program.pid, 0)
    assert status == 0, output
    if os.environ.get("SHOW_CPU"):
        print(args[0], f"cpu {usage.ru_utime:.2f} s user, {usage.ru_stime:.2f} s system")
    return time.monotonic() - start, usage.ru_maxrss / 1024, output


def resident(pid):
    text = pathlib.Path(f"/proc/{pid}/smaps_rollup").read_text()
    field = lambda name: int(re.search(rf"{name}:\s+(\d+)", text)[1]) / 1024
    return field("Rss"), field("Private_Dirty")


def main():
    keys = subprocess.Popen(["gnome-keyring-daemon", "--foreground", "--unlock", "--components=secrets"],
                            stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    keys.stdin.write(b"test")
    keys.stdin.close()
    socketserver.ThreadingTCPServer.daemon_threads = True
    server = socketserver.ThreadingTCPServer(("127.0.0.1", 0), Server)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    port = server.server_address[1]
    try:
        time.sleep(1)
        run("add", "me@example.com", "--imap", f"127.0.0.1:{port}", "--smtp", "127.0.0.1:1", "--plain", "--password-stdin", stdin="x\n")
        rows = []
        measure = lambda name, *args: rows.append((name, *run(*args)[:2]))
        measure(f"first fetch, {COUNT} mails", "sync", "--newest", str(COUNT))
        measure("fetch with nothing new", "sync")
        measure("newest 20", "list")
        measure("search, one word", "search", WORDS[7])
        measure("search, two beginnings", "search", WORDS[7][:3], WORDS[8][:3])
        assert f"{COUNT} new" not in run("sync")[2]
        for name, seconds, peak in rows:
            print(f"{name:32} {seconds:7.2f} s   peak {peak:5.1f} MB")
        size = sum(f.stat().st_size for f in (pathlib.Path(os.environ["DENLOMAIL_DATA"])).iterdir()) / 1e6
        print(f"on disk {size:.0f} MB for {sum(SIZES) / 1e6:.0f} MB of mail")

        run("assistant", "me@example.com", "read")
        bridge = subprocess.Popen([BUILD / "denlo-mail-bridge"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)

        def ask(id, method, params):
            bridge.stdin.write(json.dumps({"jsonrpc": "2.0", "id": id, "method": method, "params": params}) + "\n")
            bridge.stdin.flush()
            return json.loads(bridge.stdout.readline())

        ask(1, "initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}})
        print("bridge, just started    %5.1f MB, own memory %5.1f MB" % resident(bridge.pid))
        for i in range(2, 502):
            answer = ask(i, "tools/call", {"name": "search_mail", "arguments": {"words": WORDS[i], "limit": 50}})
            assert not answer["result"].get("isError"), answer
        print("after 500 searches      %5.1f MB, own memory %5.1f MB" % resident(bridge.pid))
        for i in range(502, 1502):
            ask(i, "tools/call", {"name": "search_mail", "arguments": {"words": WORDS[i], "limit": 50}})
        print("after 1500 searches     %5.1f MB, own memory %5.1f MB" % resident(bridge.pid))
        bridge.stdin.close()
        bridge.wait(10)
    finally:
        keys.kill()
        keys.wait()


main()
