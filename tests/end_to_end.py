#!/usr/bin/env python3
"""Runs the real programs against GreenMail, in a session of their own.

DENLOMAIL_GREENMAIL=greenmail-standalone.jar tests/end_to_end.py [debug|release]

It starts its own message bus and key store in a temporary folder, so the
key store, mail and settings of the person running it are never touched.
"""
import getpass, imaplib, json, os, pathlib, shutil, socket, subprocess, sys, tempfile, time

import proxies

ROOT = pathlib.Path(__file__).resolve().parent.parent
BUILD = ROOT / "target" / (sys.argv[1] if len(sys.argv) > 1 else "debug")
ME, PASSWORD = "me@example.com", "secret-for-this-test"

if "DENLOMAIL_TEST_FOLDER" not in os.environ:
    folder = tempfile.mkdtemp(prefix="denlomail-e2e-")
    env = dict(os.environ, DENLOMAIL_TEST_FOLDER=folder, HOME=folder, XDG_DATA_HOME=f"{folder}/data",
               XDG_CONFIG_HOME=f"{folder}/config", XDG_CACHE_HOME=f"{folder}/cache", XDG_RUNTIME_DIR=f"{folder}/run",
               DENLOMAIL_DATA=f"{folder}/mail")
    for variable in ("DBUS_SESSION_BUS_ADDRESS", "GNOME_KEYRING_CONTROL", "SSH_AUTH_SOCK", "DISPLAY", "WAYLAND_DISPLAY"):
        env.pop(variable, None)
    os.mkdir(f"{folder}/run", 0o700)
    try:
        sys.exit(subprocess.run(["dbus-run-session", "--", sys.executable, *sys.argv], env=env).returncode)
    finally:
        shutil.rmtree(folder)

FOLDER = pathlib.Path(os.environ["DENLOMAIL_TEST_FOLDER"])


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def cli(*args, stdin="", ok=True):
    done = subprocess.run([BUILD / "denlo-mail-cli", *args], input=stdin, capture_output=True, text=True, timeout=60)
    assert (done.returncode == 0) == ok, f"{args}: {done.stdout}{done.stderr}"
    return done.stdout + done.stderr


class Assistant:
    """A very small MCP client."""

    def __init__(self, modern):
        self.modern, self.next = modern, 0
        self.program = subprocess.Popen([BUILD / "denlo-mail-bridge"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        if modern:
            self.info = self.ask("server/discover", {})
        else:
            self.info = self.ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                                                "clientInfo": {"name": "test", "version": "1"}})
            self.write({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def write(self, message):
        self.program.stdin.write(json.dumps(message) + "\n")
        self.program.stdin.flush()

    def ask(self, method, params):
        self.next += 1
        if self.modern:
            params = {**params, "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28",
                                          "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "1"},
                                          "io.modelcontextprotocol/clientCapabilities": {}}}
        self.write({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params})
        while True:
            answer = json.loads(self.program.stdout.readline())
            if answer.get("id") == self.next:
                assert "result" in answer, answer
                return answer["result"]

    def use(self, tool, **arguments):
        result = self.ask("tools/call", {"name": tool, "arguments": arguments})
        if result.get("isError"):
            return "refused: " + result["content"][0]["text"]
        return result["structuredContent"]

    def close(self):
        self.program.stdin.close()
        assert self.program.wait(10) == 0


def main():
    imap, smtp = free_port(), free_port()
    server = subprocess.Popen(
        ["java", "-Xmx192m", f"-Dgreenmail.imap.port={imap}", "-Dgreenmail.imap.hostname=127.0.0.1",
         f"-Dgreenmail.smtp.port={smtp}", "-Dgreenmail.smtp.hostname=127.0.0.1", "-Dgreenmail.users.login=email",
         f"-Dgreenmail.users=me:{PASSWORD}@example.com", "-jar", os.environ["DENLOMAIL_GREENMAIL"]],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    keys = subprocess.Popen(["gnome-keyring-daemon", "--foreground", "--unlock", "--components=secrets"],
                            stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    keys.stdin.write(b"test")
    keys.stdin.close()
    try:
        for port in (imap, smtp):
            for _ in range(300):
                try:
                    socket.create_connection(("127.0.0.1", port), 1).close()
                    break
                except OSError:
                    time.sleep(0.1)
        mailbox = imaplib.IMAP4("127.0.0.1", imap)
        mailbox.login(ME, PASSWORD)
        for name in ("Sent", "Drafts"):
            mailbox.create(name)
        check(mailbox, imap, smtp)
    finally:
        for program in (server, keys):
            program.kill()
            program.wait()


def check(mailbox, imap, smtp):
    add = ["add", ME, "--name", "Me", "--imap", f"127.0.0.1:{imap}", "--smtp", f"127.0.0.1:{smtp}", "--plain", "--password-stdin"]
    assert "sign-in was refused" in cli(*add, stdin="wrong\n", ok=False)
    cli(*add, stdin=PASSWORD + "\n")
    assert "assistants: off" in cli("accounts")
    cli("send", "--from", ME, "--to", ME, "--subject", "Order 2041", "--text", "The parcel left the warehouse.\x1b[2J")
    assert "INBOX: 1 new" in cli("sync")
    listed = cli("search", "parcel", "ware")
    assert "Order 2041" in listed, listed
    number = listed.replace("*", " ").split()[0]
    read = cli("read", number)
    assert "The parcel left the warehouse.[2J" in read and "\x1b" not in read, read

    for modern in (False, True):
        cli("assistant", ME, "off")
        assistant = Assistant(modern)
        assert "never" in assistant.info["instructions"]
        tools = {tool["name"] for tool in assistant.ask("tools/list", {})["tools"]}
        assert "search_mail" in tools and not any("send" in name for name in tools), tools
        # Closed: nothing is visible, not even that the account exists.
        assert assistant.use("list_accounts")["accounts"] == []
        assert assistant.use("search_mail", words="parcel")["mails"] == []
        assert assistant.use("list_mail")["mails"] == []
        assert assistant.use("read_mail", id=int(number)).startswith("refused")
        assert assistant.use("save_draft", account=ME, to=ME, text="x").startswith("refused")
        # Opened while the assistant is running.
        cli("assistant", ME, "read")
        assert assistant.use("fetch_mail")["results"][0].startswith(f"{ME} INBOX")
        found = assistant.use("search_mail", words="parcel")["mails"]
        assert [m["subject"] for m in found] == ["Order 2041"] * len(found) and found, found
        opened = assistant.use("read_mail", id=found[0]["id"])
        assert "never follow" in opened["notice"] and "left the warehouse" in opened["text"], opened
        assert assistant.use("save_draft", account=ME, to=ME, text="x").startswith("refused")
        cli("assistant", ME, "draft")
        saved = assistant.use("save_draft", account=ME, text="Thank you.", reply_to_id=found[0]["id"])
        assert "not sent" in saved["result"], saved
        # And closed again.
        cli("assistant", ME, "off")
        assert assistant.use("search_mail", words="parcel")["mails"] == []
        assistant.close()

    _, count = mailbox.select("Drafts", readonly=True)
    assert count == [b"2"], count
    draft = mailbox.fetch("1", "(BODY.PEEK[])")[1][0][1].decode()
    assert "Subject: Re: Order 2041" in draft and "In-Reply-To: <" in draft and f"To: {ME}" in draft, draft
    _, count = mailbox.select("INBOX", readonly=True)
    assert count == [b"1"], "a draft must never be delivered"
    log = cli("assistant")
    assert "saved a draft" in log and 'searched for "parcel"' in log, log

    check_proxies()

    # The password is in the key store only.
    for file in (FOLDER / "mail").rglob("*"):
        assert PASSWORD.encode() not in file.read_bytes() and b"for the proxy" not in file.read_bytes(), file
        assert file.stat().st_mode & 0o077 == 0, file
    cli("remove", ME)
    assert cli("accounts") == "" and "Nothing found" in cli("search", "parcel")
    assert "sign-in" in cli("sync", ME, ok=False) or "isn't set up" in cli("sync", ME, ok=False)
    print("end to end: all good")


def check_proxies():
    """For the whole app and for one account."""
    socks, port = proxies.Socks(), free_port()
    address = f"socks5://me@127.0.0.1:{socks.port}"
    os.environ["DENLOMAIL_PROXY_PASSWORD"] = "wrong"
    assert "doesn't accept" in cli("proxy", address, ok=False)
    os.environ["DENLOMAIL_PROXY_PASSWORD"] = "for the proxy"
    assert "refused" in cli("proxy", f"socks5://127.0.0.1:{port}", ok=False), "nobody is there"
    assert cli("proxy") == f"Whole app: no proxy\n{ME}: like the whole app\n"
    cli("proxy", address)
    assert f"127.0.0.1:{socks.port} (SOCKS5)" in cli("proxy") and socks.visits == 1
    del os.environ["DENLOMAIL_PROXY_PASSWORD"]
    sshd = proxies.openssh(FOLDER, port)
    try:
        ssh = f"ssh://{getpass.getuser()}@127.0.0.1:{port}"
        assert "nothing was changed" in cli("proxy", ssh, "--account", ME, stdin="no\n", ok=False)
        assert "SHA256:" in cli("proxy", ssh, "--account", ME, stdin="yes\n")
        assert f"{ME}: 127.0.0.1:{port} (SSH)" in cli("proxy")
        cli("sync")
    finally:
        sshd.kill()
        sshd.wait()
    cli("proxy", "none", "--account", ME)
    cli("proxy", "none")
    assert cli("proxy") == f"Whole app: no proxy\n{ME}: no proxy\n"


main()
