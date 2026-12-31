#!/bin/bash
# Builds the flyer (two A5 on an A4) and the stickers (24 of 70 x 37 mm on an A4) as PDFs.
# Needs qrencode and Chromium. Usage: CHROME=/usr/bin/chromium ./build.sh
set -euo pipefail
cd "$(dirname "$0")"
CHROME="${CHROME:-/usr/bin/chromium}"
SITE=https://swarmrelay.duckdns.org
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT

qr() { qrencode -t SVG -l M -m 2 --svg-path --foreground=1c1b22 "$1" | sed -n '/<svg/,$p'; }
mark='<svg class="mark" viewBox="0 0 64 64"><path d="M32 6l11 6.4v12.7L32 31.5l-11-6.4V12.4z" fill="#f5a524"/><path d="M18.7 30.5l11 6.4v12.7l-11 6.4-11-6.4V36.9z" fill="#f5a524" fill-opacity=".8"/><path d="M45.3 30.5l11 6.4v12.7l-11 6.4-11-6.4V36.9z" fill="#f5a524" fill-opacity=".6"/></svg>'

flyer=$(cat <<HTML
<article class="flyer">
  <header>$mark<b>Рояк</b></header>
  <h1>Кабинетът ви е суперкомпютър. Включете го.</h1>
  <p class="lead">Рояк събира свободните компютри и телефони на училището, за да решават заедно тежки задачи.</p>
  <ul>
    <li><b>Седмично разписание.</b> Внасяте учебния план от таблица, мрежата търси, вие местите часове на ръка.</li>
    <li><b>Урок в текст.</b> Записът се превръща в текст само от вашите компютри, после звукът се изтрива.</li>
    <li><b>Опити за час.</b> Епидемия, махало, невронна мрежа: готови са и тръгват с един бутон.</li>
  </ul>
  <footer>
    <div class="qr">$(qr $SITE)</div>
    <div>
      <p class="do">Сканирайте или отворете</p>
      <p class="url">swarmrelay.duckdns.org</p>
      <p class="small">Започва в браузъра, без инсталиране.<br>Безплатен, с отворен код (GPL-3.0).</p>
    </div>
  </footer>
</article>
HTML
)
sticker="<div class=\"sticker\"><div class=\"qr\">$(qr $SITE/worker)</div><div><div class=\"name\">$mark<b>Рояк</b></div><p>Този компютър помага, докато никой не го ползва.</p><p class=\"url\">swarmrelay.duckdns.org</p></div></div>"

html() { # name, page css, body
  cat > "$tmp/$1.html" <<HTML
<!doctype html><html lang="bg"><head><meta charset="utf-8"><title>Рояк</title>
<style>
@font-face { font-family: Manrope; font-weight: 200 800; src: url("file://$PWD/../brochure/fonts/manrope-400-cyrillic.woff2"); unicode-range: U+0301, U+0400-045F, U+0490-0491, U+2116; }
@font-face { font-family: Manrope; font-weight: 200 800; src: url("file://$PWD/../brochure/fonts/manrope-400-latin.woff2"); unicode-range: U+0000-00FF, U+2000-206F; }
* { box-sizing: border-box; margin: 0; }
body { font-family: Manrope, sans-serif; font-feature-settings: "locl" 0; color: #1c1b22; -webkit-print-color-adjust: exact; }
b { font-weight: 700; }
.mark { flex: none; }
.qr svg { display: block; width: 100%; height: auto; }
$2
</style></head><body>$3</body></html>
HTML
  "$CHROME" --headless=new --disable-gpu --no-pdf-header-footer --allow-file-access-from-files \
    --virtual-time-budget=3000 --print-to-pdf="$1.pdf" "file://$tmp/$1.html" 2>/dev/null
}

html flyer '
@page { size: 297mm 210mm; margin: 0; }
body { display: flex; width: 297mm; height: 209.5mm; }
.flyer { width: 148.5mm; padding: 13mm 14mm 12mm; display: flex; flex-direction: column; }
.flyer + .flyer { border-left: 0.2mm dashed #b9bec9; }
header { display: flex; align-items: center; gap: 2.5mm; font-size: 15pt; }
header .mark { width: 10mm; }
h1 { font-size: 27pt; line-height: 1.1; font-weight: 650; letter-spacing: -0.02em; margin-top: 9mm; text-wrap: balance; }
.lead { font-size: 12pt; line-height: 1.45; margin-top: 5mm; }
ul { list-style: none; padding: 0; margin-top: 7mm; display: grid; gap: 3.6mm; }
li { font-size: 10.5pt; line-height: 1.45; border-top: 0.3mm solid #c3c7d0; padding-top: 3mm; color: #3f3e48; }
li b { color: #1c1b22; }
footer { margin-top: auto; display: flex; align-items: center; gap: 6mm; }
.qr { width: 38mm; flex: none; }
.do { font-size: 10.5pt; color: #3f3e48; }
.url { font-size: 13pt; font-weight: 700; margin-top: 0.5mm; }
.small { font-size: 9pt; line-height: 1.45; color: #3f3e48; margin-top: 2.5mm; }
' "$flyer$flyer"

html stickers '
@page { size: 210mm 297mm; margin: 0; }
body { display: grid; grid-template-columns: repeat(3, 70mm); grid-auto-rows: 37mm; height: 296mm; }
.sticker { display: flex; align-items: center; gap: 2.5mm; padding: 4.5mm 5mm 4.5mm 6mm; }
.qr { width: 25mm; flex: none; }
.name { display: flex; align-items: center; gap: 1.2mm; font-size: 11pt; }
.name .mark { width: 5.5mm; }
p { font-size: 7.4pt; line-height: 1.35; margin-top: 1.2mm; font-weight: 500; }
.url { font-size: 6.4pt; font-weight: 650; color: #3f3e48; }
' "$(for _ in $(seq 24); do echo "$sticker"; done)"
echo "Built flyer.pdf and stickers.pdf"
