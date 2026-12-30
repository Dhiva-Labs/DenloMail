"""A screen of its own for looking at and driving a window, without touching
the desktop of the person running it. Needs Xvfb and GStreamer."""
import atexit, ctypes, os, pathlib, re, subprocess, time

KEYS = {"Return": 0xFF0D, "Escape": 0xFF1B, "Down": 0xFF54, "Up": 0xFF52, "Tab": 0xFF09, "BackSpace": 0xFF08,
        "Delete": 0xFFFF, "Control": 0xFFE3, "Shift": 0xFFE1, "F5": 0xFFC2, "Page_Down": 0xFF56}


class Screen:
    def __init__(self, width=1080, height=720):
        self.width, self.height = width, height
        self.shift = (0, 0)
        read, write = os.pipe()
        self.server = subprocess.Popen(["Xvfb", "-displayfd", str(write), "-screen", "0", f"{width}x{height}x24", "-nolisten", "tcp"],
                                       pass_fds=[write], stderr=subprocess.DEVNULL)
        os.close(write)
        atexit.register(self.server.kill)
        self.name = ":" + os.read(read, 16).decode().strip()
        os.close(read)
        self.x, self.xtst = ctypes.CDLL("libX11.so.6"), ctypes.CDLL("libXtst.so.6")
        self.x.XOpenDisplay.restype = ctypes.c_void_p
        self.display = ctypes.c_void_p(self.x.XOpenDisplay(self.name.encode()))
        self.x.XDefaultRootWindow.restype = ctypes.c_ulong
        self.root = ctypes.c_ulong(self.x.XDefaultRootWindow(self.display))
        self.x.XGetImage.restype = ctypes.c_void_p
        self.x.XGetPixel.restype = ctypes.c_ulong
        self.x.XDestroyImage.argtypes = [ctypes.c_void_p]

    def run(self, program, **env):
        env = {**os.environ, "DISPLAY": self.name, "GDK_BACKEND": "x11", **env}
        env.pop("WAYLAND_DISPLAY", None)
        return subprocess.Popen(program, env=env)

    def focus(self):
        """There is no window manager here, so the window gets the keyboard and
        the whole screen by hand."""
        root, parent, children, count = ctypes.c_ulong(), ctypes.c_ulong(), ctypes.POINTER(ctypes.c_ulong)(), ctypes.c_uint()
        self.x.XQueryTree(self.display, self.root, *map(ctypes.byref, (root, parent, children, count)))
        for i in range(count.value):
            size = [ctypes.c_uint() for _ in range(4)]
            place = [ctypes.c_int() for _ in range(2)]
            window = ctypes.c_ulong(children[i])
            self.x.XGetGeometry(self.display, window, ctypes.byref(root), *map(ctypes.byref, place + size))
            if size[0].value > 200:
                self.x.XMoveResizeWindow(self.display, window, 0, 0, self.width, self.height)
                self.x.XSetInputFocus(self.display, window, 1, ctypes.c_ulong(0))
        self.x.XFlush(self.display)
        time.sleep(0.05)

    def colours(self, x, y, width, height, step=3):
        """The different colours in a part of the screen."""
        image = ctypes.c_void_p(self.x.XGetImage(self.display, self.root, x, y, width, height, ctypes.c_ulong(0xFFFFFFFF), 2))
        found = {self.x.XGetPixel(image, i, j) & 0xFFFFFF for i in range(0, width, step) for j in range(0, height, step)}
        self.x.XDestroyImage(image)
        return found

    def find_window(self):
        """Where the inside of the window begins, for a window that has a title
        bar and a place of its own. The desk's pale blue is at its corner."""
        desk = 0xE9EEF8
        for y in range(self.height - 20):
            if desk in self.colours(0, y, self.width // 4, 1, 1):
                self.shift = (next(x for x in range(self.width) if desk in self.colours(x, y + 4, 1, 1, 1)), y)
                return
        raise AssertionError("the window isn't there")

    def wait_for(self, area, seconds=20):
        """Until something is drawn in that part. Returns how long it took."""
        start = time.monotonic()
        while time.monotonic() - start < seconds:
            if len(self.colours(*area)) > 3:
                return time.monotonic() - start
            time.sleep(0.005)
        raise TimeoutError("nothing was drawn")

    def _code(self, key):
        return self.x.XKeysymToKeycode(self.display, ctypes.c_ulong(KEYS.get(key) or ord(key)))

    def _press(self, code, down):
        self.xtst.XTestFakeKeyEvent(self.display, code, down, ctypes.c_ulong(0))
        self.x.XFlush(self.display)
        time.sleep(0.01)

    def key(self, key, hold=None):
        code = self._code(key)
        if hold is None and len(key) == 1 and (key.isupper() or key in '@:"_?!+()'):
            hold = "Shift"
        if hold:
            self._press(self._code(hold), 1)
        self._press(code, 1)
        self._press(code, 0)
        if hold:
            self._press(self._code(hold), 0)

    def type(self, text):
        for letter in text:
            self.key(letter)

    def click(self, x, y, button=1):
        x, y = x + self.shift[0], y + self.shift[1]
        self.xtst.XTestFakeMotionEvent(self.display, -1, x, y, ctypes.c_ulong(0))
        for down in (1, 0):
            self.xtst.XTestFakeButtonEvent(self.display, button, down, ctypes.c_ulong(0))
        self.x.XFlush(self.display)
        time.sleep(0.02)

    def picture(self, path):
        subprocess.run(["gst-launch-1.0", "-q", "ximagesrc", f"display-name={self.name}", "num-buffers=1", "use-damage=0", "!", "videoconvert",
                        "!", "pngenc", "!", "filesink", f"location={path}"], check=True, stderr=subprocess.DEVNULL)

    def close(self):
        self.server.kill()
        self.server.wait()


def memory(pid):
    """Own memory and its fair share of what it shares with others, in MB."""
    text = pathlib.Path(f"/proc/{pid}/smaps_rollup").read_text()
    field = lambda name: int(re.search(rf"^{name}:\s+(\d+)", text, re.M)[1]) / 1024
    return {"rss": field("Rss"), "pss": field("Pss"), "own": field("Private_Dirty") + field("Private_Clean")}


def cpu(pid):
    """Processor seconds used so far."""
    fields = pathlib.Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")
