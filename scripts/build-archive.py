#!/usr/bin/env python3
"""The archive the competition asks for (the regulation's minimum folder structure), from the
committed files: the code under src/, the documents where the regulation wants them, and the
jury's documentation PDF under docs/noit/.

    just archive NUMBER [demo-video.mp4]

Writes OUT_DIR/NUMBER.zip (OUT_DIR defaults to ~/rojak-jury, outside the repository: that
documentation holds the test logins)."""

import os
import posixpath
import re
import shutil
import subprocess
import sys
import tempfile
import urllib.parse
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
AT_ROOT = {"README.md", "README.en.md", "LICENSE", "CHANGELOG.md", "CONTRIBUTING.md",
           "SECURITY.md", "CODE_OF_CONDUCT.md"}
PRESENTATION = {"docs/competition/presentation/Рояк.pptx": "presentation/presentation.pptx",
                "docs/competition/presentation/Рояк.pdf": "presentation/presentation.pdf",
                "docs/competition/presentation/сценарий.md": "presentation/сценарий.md"}
TESTS_README = """# Тестове

Модулните и пълните тестове стоят до кода, който проверяват: `src/crates/*/tests`,
`src/crates/*/src` (`#[cfg(test)]`), `src/web/src/**/*.spec.ts`, `src/web/e2e`.
Как се пускат: [docs/testing.md](../docs/testing.md). Тук са описанието на наборите и
протоколите от изпитванията на истински компютри и телефони.
"""


def placed(path):
    """Where a committed file goes in the archive; None leaves it out."""
    if path in AT_ROOT or path.startswith("AI/"):
        return path
    if path in PRESENTATION:
        return PRESENTATION[path]
    if path.startswith("docs/competition/presentation/"):
        return None
    if path.startswith("docs/tests/"):
        return "tests/" + path[len("docs/tests/"):]
    if path.startswith("docs/"):
        return path
    return "src/" + path


def relink(text, old, new, moved):
    """Relative Markdown links, followed to where their targets went."""
    def fix(match):
        target = match[1]
        if re.match(r"[a-z]+:|#|/", target):
            return match[0]
        path, hash_, anchor = target.partition("#")
        was = posixpath.normpath(posixpath.join(posixpath.dirname(old), urllib.parse.unquote(path)))
        now = moved.get(was)
        if now is None:
            # A folder: where the first file under it went, cut back to the same depth.
            under = next((f for f in moved if f.startswith(was + "/") and moved[f]), None)
            if under is None:
                return match[0]
            rest = under[len(was):]
            if not moved[under].endswith(rest):
                return match[0]
            now = moved[under][: -len(rest)]
        relative = posixpath.relpath(now, posixpath.dirname(new) or ".")
        return "](" + urllib.parse.quote(relative) + hash_ + anchor + ")"
    return re.sub(r"\]\(([^)\s]+)\)", fix, text)


def main():
    if len(sys.argv) < 2 or not re.fullmatch(r"[A-Za-z0-9-]+", sys.argv[1]):
        sys.exit("usage: build-archive.py NUMBER [demo-video.mp4]")
    number = sys.argv[1]
    video = sys.argv[2] if len(sys.argv) > 2 else None
    out = os.path.expanduser(os.environ.get("OUT_DIR", "~/rojak-jury"))
    os.makedirs(out, mode=0o700, exist_ok=True)
    listed = subprocess.run(["git", "-C", ROOT, "ls-files", "-z"], check=True,
                            capture_output=True).stdout.decode().split("\0")
    moved = {path: placed(path) for path in listed if path}
    missing = []

    with tempfile.TemporaryDirectory() as tmp:
        project = os.path.join(tmp, "project")

        def put(source, target):
            target = os.path.join(project, target)
            os.makedirs(os.path.dirname(target), exist_ok=True)
            shutil.copy2(source, target, follow_symlinks=False)

        for old, new in moved.items():
            if new is None:
                continue
            put(os.path.join(ROOT, old), new)
            if new.endswith(".md"):
                file = os.path.join(project, new)
                with open(file, encoding="utf-8") as f:
                    text = f.read()
                with open(file, "w", encoding="utf-8") as f:
                    f.write(relink(text, old, new, moved))
            if old.startswith("docs/competition/documentation/img/"):
                put(os.path.join(ROOT, old), "assets/" + old.rsplit("/", 1)[1])

        with open(os.path.join(project, "tests", "README-tests.md"), "w", encoding="utf-8") as f:
            f.write(TESTS_README)

        subprocess.run(["bash", os.path.join(ROOT, "scripts", "build-documentation.sh")],
                       check=True, env={**os.environ, "OUT_DIR": out})
        put(os.path.join(out, "Рояк-с-профили.pdf"), f"docs/noit/{number}.pdf")

        if video:
            put(video, "demo/demo-video.mp4")
        else:
            missing.append("demo/demo-video.mp4")
        for wanted in ["docs/user-guide.pdf", "presentation/presentation.pptx"]:
            if not os.path.exists(os.path.join(project, wanted)):
                missing.append(wanted)

        archive = os.path.join(out, f"{number}.zip")
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
            for folder, _, files in os.walk(project):
                for name in files:
                    full = os.path.join(folder, name)
                    z.write(full, os.path.relpath(full, tmp))
    print(f"Archive: {archive} ({os.path.getsize(archive) >> 20} MB)")
    if missing:
        print("Missing: " + ", ".join(missing))


if __name__ == "__main__":
    main()
