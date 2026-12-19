"""Drive the Windows console in a private child. No existing console is touched."""
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time


def child(binary, result):
    import ctypes as c
    from ctypes import wintypes as w

    api = c.WinDLL("kernel32", use_last_error=True)
    api.GetStdHandle.restype = w.HANDLE
    keyboard = w.HANDLE(api.GetStdHandle(-10))

    class Key(c.Structure):
        _fields_ = [("event", w.WORD), ("down", w.BOOL), ("repeat", w.WORD),
                    ("key", w.WORD), ("scan", w.WORD), ("char", w.WCHAR),
                    ("flags", w.DWORD)]

    def require(ok):
        if not ok:
            raise c.WinError(c.get_last_error())

    def send(ch, ctrl=False, key=None):
        count = w.DWORD()
        keys = (Key*2)(*(Key(1, down, 1, key or ord(ch.upper()), 0,
                          chr(ord(ch.upper())-64) if ctrl and ch.isalpha() else ch, 8 if ctrl else 0)
                         for down in (1, 0)))
        require(api.WriteConsoleInputW(keyboard, keys, 2, c.byref(count)))
        assert count.value == 2

    def wait(word):
        deadline = time.monotonic()+15
        captured = ""
        while time.monotonic() < deadline:
            if app.poll() is not None:
                raise RuntimeError("room exited early")
            api.CreateFileW.restype = w.HANDLE
            out = w.HANDLE(api.CreateFileW("CONOUT$", 0x80000000, 3, None, 3, 0, None))
            require(out.value != w.HANDLE(-1).value)
            try:
                buf, n = c.create_unicode_buffer(8192), w.DWORD()
                require(api.ReadConsoleOutputCharacterW(out, buf, 8192, 0, c.byref(n)))
                captured = buf[:n.value]
            finally:
                api.CloseHandle(out)
            if word in captured:
                return
            time.sleep(.1)
        raise TimeoutError((word, captured[:180]))

    os.environ["GLADSHEIM_HOME"] = str(result.parent/"state")
    os.environ["GLADSHEIM_WORK"] = str(result.parent)
    os.environ.pop("GLADSHEIM_JOB", None)
    os.environ.pop("GLADSHEIM_ROOM_EXIT", None)
    with sp.Popen([binary, "engine"], stdout=sp.DEVNULL, stderr=sp.DEVNULL) as engine:
        try:
            for _ in range(100):
                if sp.run([binary, "list"], capture_output=True).returncode == 0:
                    break
                time.sleep(.05)
            else:
                raise RuntimeError("engine unavailable")
            with sp.Popen([binary, "room"]) as app:
                try:
                    wait("Choose how to start")
                    send("g")
                    wait("F2 queue")
                    for ch in "first line":
                        send(ch)
                    send("\r")
                    send("\n", ctrl=True, key=13)
                    for ch in "second line":
                        send(ch)
                    wait("first line")
                    wait("second line")
                    send("\x1b")
                    wait("GLADSHEIM")
                    send("g")
                    wait("first line")
                    wait("second line")
                    assert b'"data":[]' in sp.check_output([binary, "--json", "list"])
                    send("\0", key=0x71)  # VK_F2
                    wait("Pause")
                    # A chat keeps the focus in its message field. Esc reaches the command keys.
                    send("\x1b", key=0x1b)
                    time.sleep(.3)
                    send("q")
                    wait("Leave active thread?")
                    send("k")
                    assert app.wait(timeout=10) == 0
                finally:
                    if app.poll() is None:
                        app.kill()
            import json
            room, = json.loads(sp.check_output([binary, "--json", "list"]))["data"]
            assert room["question"] == "first line\nsecond line", room["question"]
        finally:
            if engine.poll() is None:
                engine.kill()


if __name__ == "__main__":
    if os.name != "nt":
        sys.exit("Windows only")
    if len(sys.argv) == 2:
        with tempfile.TemporaryDirectory() as folder:
            log = Path(folder)/"result"
            sp.run([sys.executable, str(Path(__file__).resolve()),
                    str(Path(sys.argv[1]).resolve()), str(log)], cwd=folder,
                   creationflags=sp.CREATE_NEW_CONSOLE, timeout=85)
            text = log.read_text(encoding="utf-8")
            print(text)
            sys.exit(0 if text == "ROOM_OK" else 1)
    else:
        import traceback
        result = Path(sys.argv[2])
        try:
            child(sys.argv[1], result)
            result.write_text("ROOM_OK", encoding="utf-8")
        except Exception:
            result.write_text(traceback.format_exc(), encoding="utf-8")
