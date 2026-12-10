# The test runner of the `pytest` template (spec 0025), run in the sandbox: imports the
# solution, runs each `test_*` function of the tests in name order, and writes the
# results to results.json after each, so a run cut short still reports what it finished.
import json, os, posix, sys, traceback

# Folders listed in name order, whatever the host's file system does: the import system
# (through posix) and the program (through os) see the same order on every machine.
_listdir, _scandir = posix.listdir, posix.scandir
def _sorted_listdir(path="."):
    names = _listdir(path)
    names.sort()
    return names
class _SortedScandir:
    def __init__(self, it):
        with it:
            self._entries = iter(sorted(it, key=lambda e: e.name))
    def __iter__(self):
        return self
    def __next__(self):
        return next(self._entries)
    def __enter__(self):
        return self
    def __exit__(self, *exc):
        self.close()
    def close(self):
        self._entries = iter(())
def _sorted_scandir(path="."):
    return _SortedScandir(_scandir(path))
posix.listdir = os.listdir = _sorted_listdir
posix.scandir = os.scandir = _sorted_scandir

sys.path.insert(0, "/work")
results = []
def save():
    with open("/work/results.json", "w") as f:
        json.dump(results, f)
def short(e):
    # The exception, and where in the solution or the tests it happened: a bare
    # `assert` says nothing by itself.
    text = f"{type(e).__name__}: {e}" if str(e) else type(e).__name__
    frames = [f for f in traceback.extract_tb(e.__traceback__)
              if f.filename in ("/work/solution.py", "/work/tests.py")]
    if frames:
        f = frames[-1]
        text += f" ({f.filename[6:]}, line {f.lineno}" + (f": {f.line}" if f.line else "") + ")"
    return text[:2048]
save()
ns = {"__name__": "tests"}
try:
    with open("/work/tests.py") as f:
        source = f.read()
    exec("from solution import *", ns)
    exec(compile(source, "/work/tests.py", "exec"), ns)
except BaseException as e:
    results.append({"name": "(loading)", "outcome": "error", "message": short(e)})
    save()
    sys.exit(0)
names = sorted(k for k, v in ns.items() if k.startswith("test_") and callable(v))
results.extend({"name": n, "outcome": "not_run", "message": ""} for n in names)
save()
for i, n in enumerate(names):
    try:
        ns[n]()
        results[i] = {"name": n, "outcome": "pass", "message": ""}
    except AssertionError as e:
        results[i] = {"name": n, "outcome": "fail", "message": short(e)}
    except BaseException as e:
        results[i] = {"name": n, "outcome": "error", "message": short(e)}
    save()
