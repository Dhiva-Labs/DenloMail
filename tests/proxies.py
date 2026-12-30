"""Two proxies for the tests: a small SOCKS5 one and the real OpenSSH."""
import pathlib, socket, socketserver, subprocess, threading, time


class Socks(socketserver.ThreadingTCPServer):
    """Lets "me" in with "for the proxy" and counts who came."""
    daemon_threads = True

    def __init__(self):
        super().__init__(("127.0.0.1", 0), Visitor)
        self.port, self.visits = self.server_address[1], 0
        threading.Thread(target=self.serve_forever, daemon=True).start()


class Visitor(socketserver.StreamRequestHandler):
    def handle(self):
        text = lambda: self.rfile.read(self.rfile.read(1)[0])
        text() if self.rfile.read(1) == b"\x05" else None
        self.wfile.write(b"\x05\x02")
        if self.rfile.read(1) == b"\x01":
            right = (text(), text()) == (b"me", b"for the proxy")
            self.wfile.write(b"\x01\x00" if right else b"\x01\x01")
            self.server.visits += right


def openssh(home, port):
    """Lets this user in with the key in `home`/.ssh."""
    home = pathlib.Path(home)
    (home / ".ssh").mkdir(mode=0o700, exist_ok=True)
    for key in ("host", ".ssh/id_ed25519"):
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", home / key], check=True)
    (home / "sshd").write_text(f"Port {port}\nListenAddress 127.0.0.1\nHostKey {home}/host\nPidFile none\nUsePAM no\nStrictModes no\n"
                               f"PasswordAuthentication no\nKbdInteractiveAuthentication no\nAuthorizedKeysFile {home}/.ssh/id_ed25519.pub\n")
    server = subprocess.Popen(["/usr/sbin/sshd", "-D", "-e", "-f", home / "sshd"], stderr=subprocess.DEVNULL)
    while socket.socket().connect_ex(("127.0.0.1", port)):
        time.sleep(0.05)
    return server
