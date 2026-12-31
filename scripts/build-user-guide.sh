#!/usr/bin/env bash
# docs/user-guide.pdf from the site's own guide (web/src/routes/guide), so the two say the
# same. Screenshots come from the documentation's pictures.
#
#   just user-guide
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CHROME="${CHROME:-$(command -v chromium || echo "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")}"
[ -x "$CHROME" ] || { echo "Chrome not found (set CHROME)" >&2; exit 1; }
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp -R "$ROOT/docs/competition/documentation/img" "$work/img"

python3 -I - "$ROOT/web/src/routes/guide/+page.svelte" "$work/guide.html" <<'PY'
import re, sys

source = open(sys.argv[1], encoding="utf-8").read()
site = "https://swarmrelay.duckdns.org"
body = source.split('<main class="guide">', 1)[1].split("</main>", 1)[0]
titles = re.findall(r"\{ id: '([a-z]+)', title: '([^']+)' \}", source)
toc = "".join(f'<li><a href="#{i}">{t}</a></li>' for i, t in titles)
body, n = re.subn(r'<nav class="card toc".*?</nav>', f"<h2>Съдържание</h2><ol>{toc}</ol>", body, flags=re.S)
assert n == 1 and titles, "the guide's contents changed"
body = re.sub(r"\s*<!--.*?-->", "", body, flags=re.S)
body = re.sub(r"<HowTo[^>]*/>", "", body)
body = re.sub(r"href=\{resolve\('([^']*)'\)\}", lambda m: f'href="{site}{m[1]}"', body)
body = body.replace("<details>", "<div>").replace("</details>", "</div>")
body = body.replace("<summary>", "<p><b>").replace("</summary>", "</b></p>")


def picture(section, file, caption, width):
    global body
    start = body.index(f'<section id="{section}"')
    end = body.index("</section>", start)
    figure = f'<figure><img src="img/{file}" style="width:{width}" alt=""><figcaption>{caption}</figcaption></figure>'
    body = body[:end] + figure + body[end:]


picture("volunteer", "phone.png", "Телефон, който изчислява.", "32%")
picture("network", "live-view.jpg", "Изгледът на живо на мрежата.", "90%")
picture("app", "app-agent.png", "Приложението „Рояк“.", "55%")
picture("timetable", "timetable.png", "Намереното разписание.", "90%")
left = re.findall(r"\{[#/:@]?[a-zA-Z]", body)
assert not left, f"Svelte left in the text: {left}"

html = f"""<!doctype html><html lang="bg"><head><meta charset="utf-8"><title>Рояк: ръководство</title><style>
@page {{ size: A4; margin: 20mm 18mm; @bottom-center {{ content: counter(page) " / " counter(pages); font: 10pt "Times New Roman", serif; }} }}
body {{ font: 12pt/1.5 "Times New Roman", "Liberation Serif", serif; color: #111; }}
h1 {{ font-size: 22pt; margin: 0 0 4pt; }} h2 {{ font-size: 15pt; margin: 18pt 0 6pt; break-after: avoid; }}
h3 {{ font-size: 12pt; break-after: avoid; }} dt {{ font-weight: bold; }} dd {{ margin: 0 0 6pt 18pt; }}
figure {{ margin: 10pt 0; text-align: center; break-inside: avoid; }} figure img {{ max-height: 90mm; object-fit: contain; }}
figcaption {{ font-style: italic; font-size: 10pt; }} a {{ color: #111; }} .eyebrow {{ display: none; }} code {{ font-size: 10.5pt; }}
</style></head><body>{body}<p>Сайтът: <a href="{site}">{site}</a>. Това ръководство е и на {site}/guide.</p></body></html>"""
open(sys.argv[2], "w", encoding="utf-8").write(html)
PY

"$CHROME" --headless=new --disable-gpu --no-pdf-header-footer \
  --print-to-pdf="$ROOT/docs/user-guide.pdf" "file://$work/guide.html" >/dev/null 2>&1
echo "User guide: docs/user-guide.pdf"
fc-match "Times New Roman" 2>/dev/null | grep -qi times || echo "Note: Times New Roman is not installed here; a look-alike was used."
