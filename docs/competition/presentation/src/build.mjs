// Builds the defense deck: ../Рояк.pptx (with Morph transitions and entrance
// animations) and ../сценарий.md (the script). `npm run build` in this folder.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import pptxgen from "pptxgenjs";
import { buildAssets, iconData, SIZES } from "./assets.mjs";
import { animate } from "./animate.mjs";
import { SLIDES as SCRIPT, MAIN, INTRO, OUTRO } from "./script.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const OUT_DIR = path.resolve(here, "..");
const DECK = path.join(OUT_DIR, "Рояк.pptx");

// ---------------------------------------------------------------- design tokens
const C = {
  bg: "0A0A0C",
  card: "141417",
  card2: "1C1C21",
  line: "2B2B31",
  text: "F5F5F7",
  muted: "A8A8AE",
  faint: "74747C",
  amber: "FFB53C",
  amber2: "F5A524",
  amberDeep: "8A5300",
  blue: "4DA3FF",
  red: "FF5B54",
  green: "3DDC84",
  idle: "2E2E34",
};
const F = { h: "Helvetica Neue", m: "Helvetica Neue Medium", l: "Helvetica Neue Light" };
const THEME = {
  name: "Рояк",
  headFontFace: F.h,
  bodyFontFace: F.h,
  colors: {
    dk1: C.bg, lt1: "FFFFFF", dk2: C.card, lt2: C.text,
    accent1: C.amber, accent2: C.blue, accent3: C.green, accent4: C.red, accent5: C.muted, accent6: C.amber2,
    hlink: C.amber, folHlink: C.amber2,
  },
};

const A = await buildAssets();
const pres = new pptxgen();
pres.layout = "LAYOUT_WIDE"; // 13.333 × 7.5 in
pres.author = "Рояк";
pres.title = "Рояк — защита на проекта, НОИТ 2027";
pres.subject = "Доброволен суперкомпютър от браузъри";
pres.theme = { headFontFace: F.h, bodyFontFace: F.h };

// ---------------------------------------------------------------- layouts
const TITLE_PH = {
  placeholder: {
    options: {
      name: "title", type: "title", x: 0.75, y: 0.98, w: 11.8, h: 1.3,
      fontFace: F.h, fontSize: 38, bold: true, color: C.text, valign: "top", align: "left", margin: 0,
      lineSpacingMultiple: 0.92,
    },
    text: "",
  },
};
const FOOTER = [
  { image: { path: A.logo, x: 0.75, y: 6.93, w: 0.2, h: 0.2 } },
  { text: { text: "Рояк", options: { x: 1.02, y: 6.89, w: 2, h: 0.28, fontFace: F.m, fontSize: 11, color: C.faint, margin: 0, valign: "middle" } } },
];
for (const bg of ["topRight", "bottomLeft", "center", "blue", "red", "plain"]) {
  pres.defineSlideMaster({
    title: `Content-${bg}`,
    background: { path: A[`bg-${bg}`] },
    objects: [...FOOTER, TITLE_PH],
    slideNumber: { x: 11.9, y: 6.89, w: 0.68, h: 0.28, fontFace: F.m, fontSize: 11, color: C.faint, align: "right" },
  });
}
pres.defineSlideMaster({ title: "Hero", background: { path: A["bg-hero"] }, objects: [] });
pres.defineSlideMaster({
  title: "Statement",
  background: { path: A["bg-center"] },
  objects: [],
});
const L = (bg) => `Content-${bg}`;

// ---------------------------------------------------------------- slide context
const plans = [];
const notes = [];
let section = "";
function setSection(title) {
  section = title;
  pres.addSection({ title });
}

// `hidden` slides are skipped by the slideshow but still open by number (type it, Enter).
function newSlide(layout, { transition = { type: "morph", dur: 1400 }, hidden = false } = {}) {
  const s = pres.addSlide({ masterName: layout, sectionTitle: section });
  const plan = { transition, groups: [], hidden };
  plans.push(plan);
  const number = plans.length;
  const counters = {};
  const groupNames = {};
  const name = (g) => {
    if (g.startsWith("!!")) return g;
    counters[g] = (counters[g] ?? 0) + 1;
    const n = `${g}__${counters[g]}`;
    (groupNames[g] ??= []).push(n);
    return n;
  };
  const ctx = {
    s,
    title(text) {
      s.addText(text, { placeholder: "title" });
    },
    eyebrow(text, color = C.amber) {
      ctx.text("eyebrow", text, { x: 0.75, y: 0.6, w: 9, h: 0.3, size: 12.5, font: F.h, bold: true, color, charSpacing: 2.5 });
    },
    text(g, text, o = {}) {
      const { size = 16, font = F.h, color = C.text, ...rest } = o;
      text = typeof text === "string" ? nbsp(text) : text.map((r) => ({ ...r, text: nbsp(r.text) }));
      s.addText(text, {
        isTextBox: true, margin: 0, valign: "top", fontFace: font, fontSize: size, color,
        objectName: name(g), ...rest,
      });
    },
    shape(g, type, o) {
      s.addShape(type, { objectName: name(g), ...o });
    },
    image(g, o) {
      s.addImage({ objectName: name(g), ...o });
    },
    async icon(g, icon, o) {
      s.addImage({ objectName: name(g), data: await iconData(icon, o.color ?? C.amber), x: o.x, y: o.y, w: o.size, h: o.size, altText: "" });
    },
    chart(g, type, data, o) {
      s.addChart(type, data, { objectName: name(g), ...o });
    },
    hex(nameOrGroup, { cx, cy, r, fill = C.amber, t = 0, line = null, lineW = 1 }) {
      s.addShape(pres.ShapeType.hexagon, {
        objectName: name(nameOrGroup),
        x: cx - r, y: cy - r * 0.8660254, w: 2 * r, h: 1.7320508 * r,
        fill: { color: fill, transparency: t },
        line: line ? { color: line, width: lineW } : { type: "none" },
      });
    },
    // A group of entrance effects. Items name either a group prefix (`g`) or a
    // morph name (`name`); a group expands to all of its shapes, same timing.
    anim(trigger, items) {
      const expanded = [];
      for (const it of items) {
        if (it.name) expanded.push(it);
        else for (const n of groupNames[it.g] ?? fail(`no group ${it.g}`)) expanded.push({ ...it, name: n });
      }
      plan.groups.push({ trigger, items: expanded });
    },
    reserveEyebrow() {
      ctx.eyebrow(`РЕЗЕРВ · ${number}`, C.muted);
    },
    notes() {
      const part = SCRIPT[number - 1];
      s.addNotes(`[${part.time}]\n${part.say}`);
      notes.push(part);
    },
  };
  // The talk's progress: a hairline along the bottom edge that Morph grows from slide
  // to slide, and the section's name beside the slide number.
  if (!hidden && number > 1) {
    s.addShape(pres.ShapeType.rect, { objectName: "!!track", x: 0, y: 7.46, w: 13.333, h: 0.04, fill: { color: "1C1C21" }, line: { type: "none" } });
    s.addShape(pres.ShapeType.rect, { objectName: "!!progress", x: 0, y: 7.46, w: (13.333 * number) / MAIN, h: 0.04, fill: { color: C.amber }, line: { type: "none" } });
    if (layout.startsWith("Content-")) {
      s.addText(section, { objectName: "section", x: 8.6, y: 6.89, w: 3.2, h: 0.28, margin: 0, fontFace: F.m, fontSize: 11, color: C.faint, align: "right", valign: "middle" });
    }
  }
  return ctx;
}
// No line break inside "1 240", "70 s" or "75 %": a no-break space keeps them together.
function nbsp(t) {
  return t
    .replace(/(\d) (?=\d{3}\b)/g, "$1\u00A0")
    .replace(/(\d) (?=(s|ms|min|%|°C|MB\/s|млн\.|млрд\.)(?![\p{L}]))/gu, "$1\u00A0");
}
function fail(msg) {
  throw new Error(msg);
}

async function card(x, { g, ctx, y, w, h, icon, iconColor = C.amber, head, body, headSize = 20, bodySize = 15, num, fill = C.card, accent }) {
  ctx.shape(g, pres.ShapeType.roundRect, {
    x, y, w, h, rectRadius: 0.14, fill: { color: fill }, line: { color: accent ?? C.line, width: 1 },
  });
  let ty = y + 0.32;
  if (icon) {
    ctx.shape(g, pres.ShapeType.ellipse, { x: x + 0.3, y: y + 0.3, w: 0.62, h: 0.62, fill: { color: iconColor, transparency: 84 }, line: { type: "none" } });
    await ctx.icon(g, icon, { x: x + 0.43, y: y + 0.43, size: 0.36, color: iconColor });
    if (num) ctx.text(g, num, { x: x + w - 0.9, y: y + 0.36, w: 0.6, h: 0.3, size: 13, font: F.m, color: C.faint, align: "right" });
    ty = y + 1.15;
  }
  ctx.text(g, head, { x: x + 0.3, y: ty, w: w - 0.6, h: 0.45, size: headSize, bold: true });
  if (body) ctx.text(g, body, { x: x + 0.3, y: ty + headSize / 72 + 0.18, w: w - 0.6, h: h - (ty - y) - 0.5, size: bodySize, color: C.muted, lineSpacingMultiple: 1.05 });
}

// ---------------------------------------------------------------- the swarm of 19 cells
// Axial coordinates of a hexagonal patch: the centre, then rings 1 and 2.
const PATCH = (() => {
  const dirs = [[1, 0], [1, -1], [0, -1], [-1, 0], [-1, 1], [0, 1]];
  const cells = [[0, 0]];
  for (let ring = 1; ring <= 2; ring++) {
    let q = -ring, r = ring; // start at direction 4 × ring
    for (let side = 0; side < 6; side++) {
      for (let k = 0; k < ring; k++) {
        cells.push([q, r]);
        q += dirs[side][0];
        r += dirs[side][1];
      }
    }
  }
  return cells;
})();
const patchXY = (cx, cy, size) => PATCH.map(([q, r]) => [cx + size * 1.5 * q, cy + size * Math.sqrt(3) * (r + q / 2)]);
const CELL = (i) => `!!c${String(i).padStart(2, "0")}`;
// The live view's palette: amber = a GPU device, blue = a CPU device, dark = waiting.
const HERO_STYLE = [
  [C.amber, 0],
  [C.amber, 0], [C.amber2, 0], [C.amber, 15], [C.blue, 0], [C.amber, 0], [C.amber2, 10],
  [C.amber, 35], ["empty"], [C.amber, 55], [C.blue, 30], ["empty"], [C.amber, 20],
  [C.amber, 60], ["empty"], [C.blue, 0], [C.amber, 40], ["empty"], [C.amber, 25],
];
function swarm(ctx, positions, { r, style = HERO_STYLE, mono = null, monoT = null }) {
  positions.forEach(([cx, cy], i) => {
    const [fill, t] = mono ? [mono, typeof monoT === "function" ? monoT(i) : monoT ?? 0] : style[i];
    if (fill === "empty") ctx.hex(CELL(i), { cx, cy, r, fill: C.card2, t: 0, line: "3A3A41", lineW: 1 });
    else ctx.hex(CELL(i), { cx, cy, r, fill, t });
  });
}
const ringOrder = (delay0, step) => PATCH.map((_, i) => ({ name: CELL(i), fx: "pop", dur: 650, delay: delay0 + (i === 0 ? 0 : i <= 6 ? step * (1 + i * 0.35) : step * (3 + (i - 6) * 0.3)) }));

// ================================================================= SECTION: Откриване
setSection("Откриване");

// 1 — Title
{
  const x = newSlide("Hero", { transition: { type: "fade", dur: 900 } });
  x.image("glow", { path: A["glow-amber"], x: 6.25, y: 0.25, w: 7, h: 7, transparency: 30 });
  swarm(x, patchXY(9.75, 3.75, 0.74), { r: 0.69 });
  x.text("kicker", "НОИТ 2027 · РАЗПРЕДЕЛЕНИ ПРИЛОЖЕНИЯ", { x: 0.75, y: 2.05, w: 6.2, h: 0.32, size: 12.5, bold: true, color: C.amber, charSpacing: 2.5 });
  x.text("name", "Рояк", { x: 0.68, y: 2.42, w: 6.2, h: 1.75, size: 116, bold: true, lineSpacingMultiple: 0.9 });
  x.text("tag", "Суперкомпютър от браузърите\nв тази зала.", { x: 0.75, y: 4.3, w: 6.2, h: 1.1, size: 28, font: F.l, color: C.text, lineSpacingMultiple: 1.0 });
  x.text("url", "swarmrelay.duckdns.org", { x: 0.75, y: 5.75, w: 6.2, h: 0.35, size: 14, font: F.m, color: C.muted });
  x.anim("auto", [
    { g: "glow", fx: "fade", dur: 1600, delay: 0 },
    ...ringOrder(150, 140),
    { g: "kicker", fx: "float", dur: 800, delay: 500 },
    { g: "name", fx: "float", dur: 1000, delay: 650 },
    { g: "tag", fx: "float", dur: 900, delay: 900 },
    { g: "url", fx: "fade", dur: 900, delay: 1300 },
  ]);
  x.notes();
}

// 2 — Hook: the cells scatter into the devices of the room
{
  const x = newSlide("Statement", { transition: { type: "morph", dur: 1900 } });
  let seed = 11;
  const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
  const pts = [];
  while (pts.length < 19) {
    const p = [0.6 + rnd() * 12.1, 0.5 + rnd() * 6.5];
    const inText = p[0] > 0.9 && p[0] < 12.4 && p[1] > 2.05 && p[1] < 5.55;
    if (!inText && pts.every((q) => Math.hypot(q[0] - p[0], q[1] - p[1]) > 1.25)) pts.push(p);
  }
  pts.forEach(([cx, cy], i) => {
    const blue = [4, 10, 15].includes(i);
    x.hex(CELL(i), { cx, cy, r: 0.13 + ((i * 7) % 5) * 0.025, fill: blue ? C.blue : i % 3 ? C.amber : C.amber2, t: 0 });
  });
  x.text("l1", [
    { text: "Във всеки джоб в тази зала", options: { breakLine: true } },
    { text: "има графичен процесор.", options: { color: C.amber } },
  ], { x: 0.9, y: 2.45, w: 11.5, h: 1.8, size: 50, bold: true, align: "center", lineSpacingMultiple: 0.98 });
  x.text("l2", "Заедно тези устройства са суперкомпютър. Никой не ги е свързал.", { x: 0.9, y: 4.5, w: 11.5, h: 0.6, size: 24, font: F.l, color: C.muted, align: "center" });
  x.anim("auto", [
    { g: "l1", fx: "float", dur: 1000, delay: 200 },
    { g: "l2", fx: "float", dur: 1000, delay: 1500 },
  ]);
  x.notes();
}

// 3 — The problem: the cells go dark, a row of idle machines
{
  const x = newSlide(L("topRight"), { transition: { type: "morph", dur: 1600 } });
  x.eyebrow("ПРОБЛЕМЪТ");
  x.title("Мощта вече е в училището.\nСтои неизползвана.");
  PATCH.forEach((_, i) => x.hex(CELL(i), { cx: 0.95 + i * 0.633, cy: 6.22, r: 0.165, fill: C.idle, t: 0 }));
  const cols = [
    ["~75 %", "от седмицата училищният компютърен кабинет стои свободен. Различно за всеки кабинет."],
    ["0", "инсталации позволява училищният компютър. BOINC и Folding@home искат права на администратор."],
    ["Дни", "съставя заместник-директорът седмичното разписание — на ръка или с програма на един компютър."],
  ];
  cols.forEach(([big, small], i) => {
    const cx = 0.75 + i * 4.1;
    x.text(`col${i}`, big, { x: cx, y: 2.75, w: 3.7, h: 1.25, size: 72, font: F.l, color: C.amber });
    x.text(`col${i}`, small, { x: cx, y: 4.05, w: 3.55, h: 1.4, size: 17, color: C.muted, lineSpacingMultiple: 1.08 });
  });
  x.anim("auto", [0, 1, 2].map((i) => ({ g: `col${i}`, fx: "float", dur: 900, delay: 400 + i * 260 })));
  x.notes();
}

// 4 — The idea
{
  const x = newSlide(L("bottomLeft"), { transition: { type: "morph", dur: 1600 } });
  x.eyebrow("ИДЕЯТА");
  x.title("Едно отваряне на страница.\nНищо не се инсталира.");
  swarm(x, patchXY(11.85, 1.3, 0.19), { r: 0.175 });
  const steps = [
    ["scan", "Включване", "QR код или връзка. Компютри в кабинета, лаптопи и телефони — всеки модерен браузър.", "01"],
    ["cpu", "Изчисляване", "На видеокартата с WebGPU. Без видеокарта — на процесора с WebAssembly. В отделна нишка.", "02"],
    ["check", "Проверка", "Всяка част се изчислява от две устройства. Контролни части и репутация хващат измамниците.", "03"],
  ];
  for (let i = 0; i < 3; i++) {
    const [icon, head, body, num] = steps[i];
    await card(0.75 + i * 4.1, { g: `step${i}`, ctx: x, y: 2.8, w: 3.7, h: 3.15, icon, head, body, num, headSize: 22, bodySize: 16 });
    if (i < 2) x.shape(`arrow${i}`, pres.ShapeType.chevron, { x: 4.5 + i * 4.1, y: 4.2, w: 0.2, h: 0.36, fill: { color: C.amber, transparency: 30 }, line: { type: "none" } });
  }
  x.anim("auto", [
    { g: "step0", fx: "float", dur: 800, delay: 400 },
    { g: "arrow0", fx: "left", dur: 500, delay: 800 },
    { g: "step1", fx: "float", dur: 800, delay: 900 },
    { g: "arrow1", fx: "left", dur: 500, delay: 1300 },
    { g: "step2", fx: "float", dur: 800, delay: 1400 },
  ]);
  x.notes();
}

// 5 — Join now: the cells ring the phone
{
  const x = newSlide(L("center"), { transition: { type: "morph", dur: 1700 } });
  const pcx = 3.35, pcy = 3.95;
  PATCH.forEach((_, i) => {
    const a = -Math.PI / 2 + (i / 19) * Math.PI * 2;
    x.hex(CELL(i), { cx: pcx + 2.62 * Math.cos(a), cy: pcy + 2.62 * Math.sin(a), r: 0.15, fill: [4, 10, 15].includes(i) ? C.blue : C.amber, t: (i * 37) % 60 });
  });
  x.image("glow", { path: A["glow-amber"], x: pcx - 2.6, y: pcy - 2.6, w: 5.2, h: 5.2, transparency: 55 });
  x.shape("phone", pres.ShapeType.roundRect, { x: 1.86, y: 1.66, w: 2.98, h: 4.58, rectRadius: 0.38, fill: { color: "050506" }, line: { color: "3A3A41", width: 1.5 } });
  x.shape("phone", pres.ShapeType.roundRect, { x: 1.98, y: 1.78, w: 2.74, h: 4.34, rectRadius: 0.3, fill: { color: "FAFAFB" }, line: { type: "none" } });
  x.image("phone", { path: A.phone, x: 1.98, y: 1.95, w: 2.74, h: 2.74 * (SIZES.phone[1] / SIZES.phone[0]), altText: "Страницата за доброволеца на телефон: бутон „Спри“ и „Помагате в момента“" });
  x.text("pill", [{ text: "●  ", options: { color: C.red } }, { text: "НА ЖИВО" }], { x: 6.55, y: 1.25, w: 2.2, h: 0.32, size: 12.5, bold: true, color: C.text, charSpacing: 2.5 });
  x.text("head", "Включете се сега.", { x: 6.5, y: 1.72, w: 6.3, h: 0.95, size: 46, bold: true });
  x.text("lead", "Сканирайте QR кода на екрана с телефона си.", { x: 6.55, y: 2.85, w: 6.0, h: 0.9, size: 24, font: F.l, color: C.text });
  const rows = [
    ["box", "Нищо не се инсталира"],
    ["gauge", "Работи на 75 % мощност"],
    ["stop", "„Спри“ спира всичко"],
  ];
  for (let i = 0; i < 3; i++) {
    const y = 4.15 + i * 0.68;
    x.shape(`row${i}`, pres.ShapeType.ellipse, { x: 6.55, y, w: 0.46, h: 0.46, fill: { color: C.amber, transparency: 84 }, line: { type: "none" } });
    await x.icon(`row${i}`, rows[i][0], { x: 6.65, y: y + 0.1, size: 0.26 });
    x.text(`row${i}`, rows[i][1], { x: 7.2, y: y + 0.07, w: 5, h: 0.4, size: 19, color: C.text });
  }
  x.anim("auto", [
    { g: "glow", fx: "fade", dur: 1200, delay: 0 },
    { g: "phone", fx: "zoom", dur: 900, delay: 100 },
    { g: "pill", fx: "fade", dur: 600, delay: 400 },
    { g: "head", fx: "float", dur: 900, delay: 500 },
    { g: "lead", fx: "float", dur: 900, delay: 750 },
    ...[0, 1, 2].map((i) => ({ g: `row${i}`, fx: "left", dur: 700, delay: 1100 + i * 200 })),
  ]);
  x.notes();
}

// ================================================================= SECTION: Демонстрация
setSection("Демонстрация");

// 6 — Demo 1: render and chaos (also the fallback if the network fails)
{
  const x = newSlide(L("red"), { transition: { type: "morph", dur: 1200 } });
  x.eyebrow("ДЕМОНСТРАЦИЯ 1");
  x.title("Картина, изчислена от залата");
  const iw = 7.45, ih = iw * (SIZES.liveRender[1] / SIZES.liveRender[0]);
  x.shape("shot", pres.ShapeType.roundRect, { x: 0.7, y: 2.2, w: iw + 0.1, h: ih + 0.1, rectRadius: 0.12, fill: { color: C.card }, line: { color: C.line, width: 1 } });
  x.image("shot", { path: A.liveRender, x: 0.75, y: 2.25, w: iw, h: ih, rounding: false, altText: "Изгледът на живо: картина с две стъклени сфери, изчислена плочка по плочка" });
  const events = [
    [C.amber, "Устройство изчезва", "Частите му се връщат в опашката и се изчисляват от друго устройство."],
    [C.red, "Измамник", "Хванат за 3,1–3,4 s и блокиран. Работата му се проверява отново."],
    [C.red, "Двама в сговор", "Хванати за около 70 s. Приетите им 49 части — преизчислени за 11 s."],
  ];
  events.forEach(([color, head, body], i) => {
    const y = 2.25 + i * 1.45;
    x.shape(`ev${i}`, pres.ShapeType.roundRect, { x: 8.55, y, w: 4.05, h: 1.3, rectRadius: 0.12, fill: { color: C.card }, line: { color: C.line, width: 1 } });
    x.shape(`ev${i}`, pres.ShapeType.ellipse, { x: 8.82, y: y + 0.3, w: 0.16, h: 0.16, fill: { color }, line: { type: "none" } });
    x.text(`ev${i}`, head, { x: 9.15, y: y + 0.2, w: 3.3, h: 0.36, size: 17, bold: true });
    x.text(`ev${i}`, body, { x: 9.15, y: y + 0.58, w: 3.3, h: 0.66, size: 14, color: C.muted, lineSpacingMultiple: 1.02 });
  });
  x.anim("auto", [{ g: "shot", fx: "zoom", dur: 1000, delay: 200 }]);
  for (let i = 0; i < 3; i++) x.anim("click", [{ g: `ev${i}`, fx: "right", dur: 700, delay: 0 }]);
  x.notes();
}

// 7 — Demo 2: a school's timetable
{
  const x = newSlide(L("bottomLeft"), { transition: { type: "morph", dur: 1200 } });
  x.eyebrow("ДЕМОНСТРАЦИЯ 2");
  x.title("Разписанието на едно училище");
  x.text("lead", "Заместник-директорът въвежда учебния план от електронна таблица. Всички устройства търсят разписанието едновременно, а координаторът преизчислява оценката на всяко предложено.", { x: 0.75, y: 2.2, w: 6.1, h: 1.5, size: 18, color: C.muted, lineSpacingMultiple: 1.08 });
  const stats = [
    ["1 240", "часа седмично в училище с 40 паралелки"],
    ["0,4 s", "за 2 милиона стъпки на търсене"],
    ["60 → 35", "цена с едно срещу две и повече търсения (по-малко е по-добре)"],
  ];
  stats.forEach(([big, small], i) => {
    const y = 3.85 + i * 0.9;
    x.text(`st${i}`, big, { x: 0.75, y, w: 2.55, h: 0.75, size: 38, font: F.l, color: C.amber, valign: "middle" });
    x.text(`st${i}`, small, { x: 3.4, y: y + 0.05, w: 3.5, h: 0.7, size: 15, color: C.text, valign: "middle" });
  });
  const tw = 4.85, th = tw * (SIZES.timetable[1] / SIZES.timetable[0]);
  x.shape("tt", pres.ShapeType.roundRect, { x: 7.7, y: 1.95, w: tw, h: th, rectRadius: 0.16, fill: { color: "FFFFFF" }, line: { type: "none" }, shadow: { type: "outer", color: "000000", opacity: 0.55, blur: 24, offset: 6, angle: 90 } });
  x.image("tt", { path: A.timetable, x: 7.78, y: 2.03, w: tw - 0.16, h: th - 0.16, altText: "Разписание на паралелка 8А: валидно разписание, оценка 45" });
  x.anim("auto", [
    { g: "tt", fx: "float", dur: 1000, delay: 200 },
    { g: "lead", fx: "fade", dur: 800, delay: 400 },
    ...[0, 1, 2].map((i) => ({ g: `st${i}`, fx: "left", dur: 700, delay: 700 + i * 220 })),
  ]);
  x.notes();
}

// ================================================================= SECTION: Как работи
setSection("Как работи");

// 8 — Architecture
{
  const x = newSlide(L("center"), { transition: { type: "morph", dur: 1200 } });
  x.eyebrow("КАК РАБОТИ");
  x.title("Архитектура");
  x.text("devH", "УСТРОЙСТВА", { x: 0.75, y: 2.2, w: 3.3, h: 0.3, size: 12, bold: true, color: C.muted, charSpacing: 2 });
  const devs = [["monitor", "Компютри в кабинета"], ["laptop", "Лаптопи"], ["phone", "Телефони"]];
  for (let i = 0; i < 3; i++) {
    const y = 2.6 + i * 0.86;
    x.shape("dev", pres.ShapeType.roundRect, { x: 0.75, y, w: 3.3, h: 0.7, rectRadius: 0.1, fill: { color: C.card }, line: { color: C.line, width: 1 } });
    await x.icon("dev", devs[i][0], { x: 0.97, y: y + 0.19, size: 0.32 });
    x.text("dev", devs[i][1], { x: 1.45, y: y + 0.19, w: 2.5, h: 0.34, size: 16 });
  }
  x.text("dev", "WebGPU · WebAssembly · Web Worker", { x: 0.75, y: 5.22, w: 3.3, h: 0.3, size: 12.5, color: C.amber });
  // arrows
  x.shape("ar1", pres.ShapeType.line, { x: 4.2, y: 3.65, w: 1.05, h: 0, line: { color: C.amber, width: 2, endArrowType: "triangle", beginArrowType: "triangle" } });
  x.text("ar1", "WebSocket", { x: 4.05, y: 3.2, w: 1.4, h: 0.3, size: 13, bold: true, color: C.amber, align: "center" });
  x.text("ar1", "части\nрезултати\nсигнали", { x: 4.05, y: 3.82, w: 1.4, h: 0.8, size: 11, color: C.muted, align: "center" });
  // coordinator
  x.shape("co", pres.ShapeType.roundRect, { x: 5.4, y: 2.2, w: 3.95, h: 3.45, rectRadius: 0.16, fill: { color: "18140D" }, line: { color: C.amber, width: 1.5 } });
  x.text("co", "Координатор", { x: 5.7, y: 2.42, w: 3.4, h: 0.45, size: 22, bold: true });
  x.text("co", "Rust · tokio · axum", { x: 5.7, y: 2.9, w: 3.4, h: 0.3, size: 13, color: C.muted });
  const mods = ["Опашка с наеми", "Проверка", "Обединяване", "REST API"];
  mods.forEach((m, i) => {
    const mx = 5.7 + (i % 2) * 1.72, my = 3.45 + Math.floor(i / 2) * 0.98;
    x.shape(`mod${i}`, pres.ShapeType.roundRect, { x: mx, y: my, w: 1.6, h: 0.82, rectRadius: 0.1, fill: { color: C.card2 }, line: { color: "3A3328", width: 1 } });
    x.text(`mod${i}`, m, { x: mx + 0.1, y: my, w: 1.4, h: 0.82, size: 13.5, font: F.m, align: "center", valign: "middle" });
  });
  x.shape("ar2", pres.ShapeType.line, { x: 9.5, y: 3.65, w: 0.85, h: 0, line: { color: C.amber, width: 2, endArrowType: "triangle", beginArrowType: "triangle" } });
  x.text("ar2", "SQL", { x: 9.45, y: 3.2, w: 0.95, h: 0.3, size: 13, bold: true, color: C.amber, align: "center" });
  x.shape("db", pres.ShapeType.can, { x: 10.6, y: 2.75, w: 1.95, h: 1.85, fill: { color: C.card2 }, line: { color: C.blue, width: 1.5 } });
  x.text("db", "PostgreSQL", { x: 10.45, y: 3.55, w: 2.25, h: 0.4, size: 16, bold: true, align: "center" });
  x.text("db", "задачи · части\nрезултати · мрежи", { x: 10.45, y: 4.75, w: 2.25, h: 0.6, size: 12, color: C.muted, align: "center" });
  x.shape("con", pres.ShapeType.line, { x: 7.375, y: 5.7, w: 0, h: 0.42, line: { color: C.amber, width: 2, beginArrowType: "triangle", endArrowType: "triangle" } });
  x.shape("con", pres.ShapeType.roundRect, { x: 5.4, y: 6.15, w: 3.95, h: 0.55, rectRadius: 0.1, fill: { color: C.card }, line: { color: C.line, width: 1 } });
  x.text("con", "Конзола и изглед на живо · SvelteKit", { x: 5.4, y: 6.15, w: 3.95, h: 0.55, size: 14, align: "center", valign: "middle" });
  x.text("note", "Една и съща логика на Rust проверява в координатора и изчислява в браузъра като WebAssembly.", { x: 10.0, y: 5.6, w: 2.6, h: 1.1, size: 12.5, color: C.muted, lineSpacingMultiple: 1.05 });
  x.anim("auto", [
    { g: "devH", fx: "fade", dur: 500, delay: 200 },
    { g: "dev", fx: "left", dur: 800, delay: 250 },
    { g: "ar1", fx: "wipe", dur: 600, delay: 900 },
    { g: "co", fx: "zoom", dur: 800, delay: 1300 },
    ...[0, 1, 2, 3].map((i) => ({ g: `mod${i}`, fx: "pop", dur: 600, delay: 1700 + i * 120 })),
    { g: "ar2", fx: "wipe", dur: 600, delay: 2300 },
    { g: "db", fx: "right", dur: 800, delay: 2600 },
    { g: "con", fx: "float", dur: 800, delay: 3000 },
    { g: "note", fx: "fade", dur: 800, delay: 3400 },
  ]);
  x.notes();
}

// 9 — Verification
{
  const x = newSlide(L("red"), { transition: { type: "morph", dur: 1200 } });
  x.eyebrow("ПРОВЕРКА");
  x.title("Всеки може да се включи.\nЗатова всеки резултат се проверява.");
  const layers = [
    ["copy", "Две копия", "Всяка част се изчислява от две различни устройства."],
    ["target", "Контролни части", "Части с известен отговор, неразличими от останалите."],
    ["users", "Репутация", "На доказалите се устройства се вярва. Измамниците се блокират."],
  ];
  for (let i = 0; i < 3; i++) {
    const y = 2.6 + i * 1.3;
    x.shape(`ly${i}`, pres.ShapeType.roundRect, { x: 0.75, y, w: 5.75, h: 1.15, rectRadius: 0.12, fill: { color: C.card }, line: { color: C.line, width: 1 } });
    x.text(`ly${i}`, String(i + 1), { x: 0.98, y, w: 0.4, h: 1.15, size: 26, font: F.l, color: C.amber, valign: "middle" });
    await x.icon(`ly${i}`, layers[i][0], { x: 1.45, y: y + 0.4, size: 0.34 });
    x.text(`ly${i}`, layers[i][1], { x: 2.0, y: y + 0.14, w: 4.3, h: 0.36, size: 18, bold: true });
    x.text(`ly${i}`, layers[i][2], { x: 2.0, y: y + 0.5, w: 4.35, h: 0.6, size: 13.5, color: C.muted, lineSpacingMultiple: 1.0 });
  }
  x.text("s1", "3,4 s", { x: 7.0, y: 2.6, w: 2.7, h: 0.95, size: 58, font: F.l, color: C.red });
  x.text("s1", "до блокиране на измамник", { x: 7.0, y: 3.55, w: 2.7, h: 0.6, size: 14.5, color: C.muted });
  x.text("s2", "~70 s", { x: 9.9, y: 2.6, w: 2.7, h: 0.95, size: 58, font: F.l, color: C.red });
  x.text("s2", "за двама в сговор; 49 части — преизчислени за 11 s", { x: 9.9, y: 3.55, w: 2.7, h: 0.65, size: 14.5, color: C.muted });
  x.chart("cost", pres.ChartType.bar, [{ name: "Изчисления на част", labels: ["Наивно двойно", "Рояк"], values: [2.0, 1.26] }], {
    x: 6.85, y: 4.45, w: 5.8, h: 1.75, barDir: "bar", chartColors: [C.faint, C.amber], catAxisOrientation: "maxMin",
    showValue: true, dataLabelPosition: "outEnd", dataLabelColor: C.text, dataLabelFontSize: 13, dataLabelFontFace: F.h, dataLabelFormatCode: "0.00",
    catAxisLabelColor: C.muted, catAxisLabelFontSize: 13, catAxisLabelFontFace: F.h, catAxisLineShow: false,
    valAxisHidden: true, valAxisMinVal: 0, valAxisMaxVal: 2.4, valGridLine: { style: "none" }, catGridLine: { style: "none" },
    barGapWidthPct: 45, showLegend: false, showTitle: true, title: "Изчисления на част (по-малко е по-евтино)", titleColor: C.muted, titleFontSize: 12, titleFontFace: F.h,
    varyColors: true,
  });
  x.text("src", "Подход: D. P. Anderson, BOINC (2020); L. F. G. Sarmenta (2002). Рояк: 1,20–1,26 при 400 части.", { x: 6.85, y: 6.3, w: 5.8, h: 0.4, size: 11, color: C.faint });
  x.anim("auto", [
    ...[0, 1, 2].map((i) => ({ g: `ly${i}`, fx: "left", dur: 800, delay: 300 + i * 250 })),
    { g: "s1", fx: "float", dur: 800, delay: 1200 },
    { g: "s2", fx: "float", dur: 800, delay: 1450 },
    { g: "cost", fx: "wipe", dur: 1100, delay: 1800 },
    { g: "src", fx: "fade", dur: 600, delay: 2300 },
  ]);
  x.notes();
}

// ================================================================= SECTION: Доказателства
setSection("Доказателства");

const PC = (i) => `!!pc${String(i).padStart(2, "0")}`;

// 10 — Speedup: the same job on 1 to 8 identical devices
{
  const x = newSlide(L("blue"), { transition: { type: "morph", dur: 1200 } });
  x.eyebrow("МАЩАБ");
  x.title("Осем устройства.\nДо 7,8 пъти по-бързо.");
  // Categories 1 to 8, with gaps spanned: the measured points sit at their true distances and the ideal line is straight.
  const labels = ["1", "2", "3", "4", "5", "6", "7", "8"];
  const at = (m) => labels.map((l) => (l in m ? m[l] : null));
  x.chart("curve", pres.ChartType.line, [
    { name: "Идеално", labels, values: [1, 2, 3, 4, 5, 6, 7, 8] },
    { name: "π", labels, values: at({ 1: 1, 2: 2.0, 4: 3.95, 6: 5.89, 8: 7.82 }) },
    { name: "Картина", labels, values: at({ 1: 1, 2: 1.98, 4: 3.86, 6: 5.81, 8: 7.35 }) },
  ], {
    x: 0.55, y: 2.3, w: 7.3, h: 4.2, chartColors: ["6A6A72", C.amber, C.blue], lineSize: 3,
    lineDataSymbol: "circle", lineDataSymbolSize: 9,
    displayBlanksAs: "span",
    catAxisLabelColor: C.muted, catAxisLabelFontSize: 13, catAxisLabelFontFace: F.h, catAxisTitle: "устройства", showCatAxisTitle: true, catAxisTitleColor: C.muted, catAxisTitleFontSize: 12, catAxisTitleFontFace: F.h,
    valAxisLabelColor: C.muted, valAxisLabelFontSize: 12, valAxisLabelFontFace: F.h, valAxisMinVal: 0, valAxisMaxVal: 8, valAxisMajorUnit: 2, valAxisLabelFormatCode: '0"×"',
    valGridLine: { color: "26262B", size: 0.75 }, catGridLine: { style: "none" },
    showLegend: true, legendPos: "b", legendColor: C.text, legendFontSize: 13, legendFontFace: F.h,
  });
  x.text("cap", "Еднакви устройства, всяко на свое ядро; сървърът на други. 3 повторения, разлика под 1 %.", { x: 0.75, y: 6.52, w: 7.2, h: 0.3, size: 11, color: C.faint });
  const big = [
    ["7,8×", C.amber, "π на 8 устройства: 98 % от идеалното"],
    ["7,4×", C.blue, "картина на 8 устройства: 92 %; плочките са с различна трудност"],
  ];
  big.forEach(([n, color, l], i) => {
    const y = 2.25 + i * 1.45;
    x.text(`b${i}`, n, { x: 8.4, y, w: 4.2, h: 0.9, size: 58, font: F.l, color });
    x.text(`b${i}`, l, { x: 8.4, y: y + 0.98, w: 4.2, h: 0.45, size: 14.5, color: C.muted });
  });
  x.shape("lab", pres.ShapeType.line, { x: 8.4, y: 5.4, w: 4.2, h: 0, line: { color: C.line, width: 1 } });
  for (let i = 0; i < 13; i++) x.hex(PC(i), { cx: 8.5 + i * 0.25, cy: 5.7, r: 0.1, fill: C.blue, t: 10 });
  x.text("lab", [{ text: "В кабинета: " , options: { bold: true, color: C.text } }, { text: "13 компютъра от 2011 г. изчисляват картина 1920×1080 с 2,1 млрд. светлинни пътя за 70 s, без разминаване.", options: { color: C.muted } }], { x: 8.4, y: 5.92, w: 4.2, h: 0.9, size: 13, lineSpacingMultiple: 1.0 });
  x.anim("auto", [
    { g: "curve", fx: "wipe", dur: 1400, delay: 300 },
    { g: "cap", fx: "fade", dur: 600, delay: 900 },
    { g: "b0", fx: "float", dur: 800, delay: 1000 },
    { g: "b1", fx: "float", dur: 800, delay: 1250 },
  ]);
  x.anim("click", [{ g: "lab", fx: "fade", dur: 700, delay: 0 }, ...Array.from({ length: 13 }, (_, i) => ({ name: PC(i), fx: "pop", dur: 450, delay: 100 + i * 50 }))]);
  x.notes();
}

// 11 — AI that is checked: a model writes code, the swarm tests it (stage 2)
{
  const x = newSlide(L("center"), { transition: { type: "morph", dur: 1200 } });
  x.eyebrow("ИЗКУСТВЕН ИНТЕЛЕКТ · ВТОРИ ЕТАП");
  x.title("ИИ пише код.\nРоят го проверява.");
  const flow = [
    ["file", "Задача с видими и скрити тестове", "пишещият компютър вижда само видимите"],
    ["brain", "Компютър с модела пише и поправя", "Qwen4 35B, докато минат видимите тестове"],
    ["check", "Две други машини го пускат", "в затворена среда, и със скритите тестове"],
  ];
  for (let i = 0; i < 3; i++) {
    const y = 2.65 + i * 0.86;
    x.shape(`fl${i}`, pres.ShapeType.ellipse, { x: 0.75, y, w: 0.56, h: 0.56, fill: { color: C.amber, transparency: 84 }, line: { type: "none" } });
    await x.icon(`fl${i}`, flow[i][0], { x: 0.87, y: y + 0.12, size: 0.32 });
    x.text(`fl${i}`, [{ text: flow[i][1], options: { bold: true, breakLine: true } }, { text: flow[i][2], options: { color: C.muted, fontSize: 14 } }], { x: 1.55, y: y - 0.04, w: 5.2, h: 0.7, size: 17, lineSpacingMultiple: 1.0 });
    if (i < 2) x.shape(`fl${i}`, pres.ShapeType.line, { x: 1.03, y: y + 0.6, w: 0, h: 0.22, line: { color: C.amber, width: 1.25, transparency: 40 } });
  }
  x.text("s1", [{ text: "385" }, { text: " от 500", options: { fontSize: 30, color: C.muted } }], { x: 7.3, y: 2.5, w: 5.3, h: 0.95, size: 60, font: F.l, color: C.amber });
  x.text("s1", "задачи от MBPP, решени и проверени", { x: 7.3, y: 3.45, w: 5.3, h: 0.4, size: 15, color: C.muted });
  x.text("s2", "59", { x: 7.3, y: 4.0, w: 5.3, h: 0.85, size: 48, font: F.l, color: C.text });
  x.text("s2", "минаха видимия тест, но не и скритите", { x: 7.3, y: 4.85, w: 5.3, h: 0.4, size: 15, color: C.muted });
  x.shape("story", pres.ShapeType.roundRect, { x: 0.75, y: 5.45, w: 11.85, h: 1.15, rectRadius: 0.12, fill: { color: "1F1A10" }, line: { color: "5A4419", width: 1 } });
  await x.icon("story", "alert", { x: 1.0, y: 5.82, size: 0.4 });
  x.text("story", [
    { text: "Linux и macOS даваха различен резултат. ", options: { bold: true, color: C.text } },
    { text: "Причината: двете системи подреждат файловете в папка различно, а Python ги чете при всяко внасяне. Сега средата е един подреден архив и три компютъра дават побитово еднакви резултати.", options: { color: C.muted } },
  ], { x: 1.6, y: 5.45, w: 10.8, h: 1.15, size: 15, valign: "middle", lineSpacingMultiple: 1.05 });
  x.anim("auto", [
    ...[0, 1, 2].map((i) => ({ g: `fl${i}`, fx: "left", dur: 700, delay: 300 + i * 230 })),
    { g: "s1", fx: "float", dur: 900, delay: 1100 },
    { g: "s2", fx: "float", dur: 900, delay: 1350 },
  ]);
  x.anim("click", [{ g: "story", fx: "float", dur: 800, delay: 0 }]);
  x.notes();
}

// 12 — The app: lend the computer, start the school's jobs, an agent that writes code
{
  const x = newSlide(L("bottomLeft"), { transition: { type: "morph", dur: 1200 } });
  x.eyebrow("ПРИЛОЖЕНИЕ · ВТОРИ ЕТАП");
  x.title("Приложение за компютъра.\nИ агент, който пише код.");
  const rows = [
    ["laptop", "Включва компютъра с едно натискане", "Без команди: мрежа по код, кога и колко. Показва какво е изчислил, час по час."],
    ["school", "Задачите на училището от прозореца", "Същият профил като в сайта: π, картини, невронни мрежи, въпроси към ИИ."],
    ["code", "Агент, който пише код", "Моделът работи на компютрите в кабинета, а файловете остават тук. Пита преди всяка промяна; всяка се връща."],
  ];
  for (let i = 0; i < 3; i++) {
    const y = 2.45 + i * 1.08;
    const [icon, head, body] = rows[i];
    x.shape(`ap${i}`, pres.ShapeType.ellipse, { x: 0.75, y, w: 0.52, h: 0.52, fill: { color: C.amber, transparency: 84 }, line: { type: "none" } });
    await x.icon(`ap${i}`, icon, { x: 0.86, y: y + 0.11, size: 0.3 });
    x.text(`ap${i}`, head, { x: 1.5, y: y - 0.02, w: 4.9, h: 0.36, size: 17, bold: true });
    x.text(`ap${i}`, body, { x: 1.5, y: y + 0.36, w: 4.9, h: 0.62, size: 13.5, color: C.muted, lineSpacingMultiple: 1.04 });
  }
  x.text("door", [
    { text: "Само в частна мрежа: ", options: { bold: true, color: C.text } },
    { text: "кодът и въпросите не стигат до чужди компютри. На модела в кабинета: модул и 8 теста, пуснати и минали, за 51 s.", options: { color: C.muted } },
  ], { x: 0.75, y: 5.75, w: 5.65, h: 0.8, size: 13.5, lineSpacingMultiple: 1.05 });
  const aw = 5.55, ah = aw * (SIZES.appAgent[1] / SIZES.appAgent[0]);
  x.shape("app", pres.ShapeType.roundRect, { x: 7.05, y: 2.4, w: aw, h: ah, rectRadius: 0.12, fill: { color: "0B0906" }, line: { color: C.line, width: 1 }, shadow: { type: "outer", color: "000000", opacity: 0.55, blur: 24, offset: 6, angle: 90 } });
  x.image("app", { path: A.appAgent, x: 7.05, y: 2.4, w: aw, h: ah, rounding: false, altText: "Приложението Рояк на истинския модел: 8 теста минаха, агентът обобщава на български" });
  if (2.4 + ah > 6.75) fail(`app shot too tall: ${2.4 + ah}`);
  x.anim("auto", [
    { g: "app", fx: "float", dur: 1000, delay: 200 },
    ...[0, 1, 2].map((i) => ({ g: `ap${i}`, fx: "left", dur: 700, delay: 500 + i * 220 })),
    { g: "door", fx: "fade", dur: 800, delay: 1300 },
  ]);
  x.notes();
}

// 13 — Safety and engineering quality
{
  const x = newSlide(L("topRight"), { transition: { type: "morph", dur: 1200 } });
  x.eyebrow("СИГУРНОСТ И КАЧЕСТВО");
  x.title("Безопасно за доброволеца.\nДоказано с тестове.");
  const safe = [
    ["gauge", "75 % мощност по подразбиране", "Пауза при скрита страница и под 30 % батерия."],
    ["stop", "„Спри“ спира всичко", "Частта се връща в опашката и се изчислява от друг."],
    ["lock", "Само известен код", "Проверен хеш; чужд код без мрежа и файлове."],
    ["key", "Шифровано навсякъде", "TLS 1.3 навсякъде, ключ за всяко устройство."],
  ];
  for (let i = 0; i < 4; i++) {
    const y = 2.62 + i * 0.9;
    const [icon, head, body] = safe[i];
    const color = i >= 2 ? C.green : C.amber;
    x.shape(`sf${i}`, pres.ShapeType.ellipse, { x: 0.75, y, w: 0.52, h: 0.52, fill: { color, transparency: 84 }, line: { type: "none" } });
    await x.icon(`sf${i}`, icon, { x: 0.86, y: y + 0.11, size: 0.3, color });
    x.text(`sf${i}`, head, { x: 1.5, y: y - 0.02, w: 5.2, h: 0.36, size: 17, bold: true });
    x.text(`sf${i}`, body, { x: 1.5, y: y + 0.36, w: 5.2, h: 0.4, size: 13.5, color: C.muted });
  }
  x.shape("div", pres.ShapeType.line, { x: 6.9, y: 2.65, w: 0, h: 3.3, line: { color: C.line, width: 1 } });
  const stats = [
    ["420+", "теста на Rust, много срещу истинска база"],
    ["166", "модулни теста на интерфейса (Vitest)"],
    ["3", "браузърни двигателя в тестовете от край до край"],
    ["31", "спецификации с критерии за приемане"],
  ];
  stats.forEach(([n, l], i) => {
    const cx = 7.35 + (i % 2) * 2.75, cy = 2.5 + Math.floor(i / 2) * 1.75;
    x.text(`q${i}`, n, { x: cx, y: cy, w: 2.6, h: 0.95, size: 56, font: F.l, color: i === 0 ? C.amber : C.text });
    x.text(`q${i}`, l, { x: cx, y: cy + 0.95, w: 2.5, h: 0.7, size: 13.5, color: C.muted, lineSpacingMultiple: 1.04 });
  });
  const pills = ["CI при всяко качване", "нощна проверка на живия сайт", "одит на зависимостите", "нощни архиви с проверка", "OpenAPI 3.1"];
  let px = 0.75;
  pills.forEach((t) => {
    const w = 0.4 + t.length * 0.088;
    x.shape("pills", pres.ShapeType.roundRect, { x: px, y: 6.2, w, h: 0.4, rectRadius: 0.2, fill: { color: C.card2 }, line: { color: C.line, width: 1 } });
    x.text("pills", t, { x: px, y: 6.2, w, h: 0.4, size: 12, font: F.m, color: C.text, align: "center", valign: "middle" });
    px += w + 0.14;
  });
  if (px > 12.65) fail(`pills overflow: ${px}`);
  x.anim("auto", [
    ...[0, 1, 2, 3].map((i) => ({ g: `sf${i}`, fx: "left", dur: 700, delay: 300 + i * 160 })),
    { g: "div", fx: "fade", dur: 600, delay: 900 },
    ...[0, 1, 2, 3].map((i) => ({ g: `q${i}`, fx: "float", dur: 800, delay: 1000 + i * 160 })),
    { g: "pills", fx: "fade", dur: 800, delay: 1700 },
  ]);
  x.notes();
}

// ================================================================= SECTION: Край
setSection("Край");

// 14 — Closing: the swarm lights up
{
  const x = newSlide("Hero", { transition: { type: "fade", dur: 1200 } });
  x.image("glow", { path: A["glow-amber"], x: 6.25, y: 0.25, w: 7, h: 7, transparency: 15 });
  swarm(x, patchXY(9.75, 3.75, 0.74), { r: 0.69, mono: C.amber, monoT: (i) => (i === 0 ? 0 : i <= 6 ? 8 : 22) });
  x.text("kicker", "БЛАГОДАРЯ", { x: 0.75, y: 1.15, w: 6, h: 0.32, size: 12.5, bold: true, color: C.amber, charSpacing: 2.5 });
  x.text("l1", "Всяко училище вече\nима суперкомпютър.", { x: 0.72, y: 1.6, w: 6.05, h: 1.5, size: 37, bold: true, lineSpacingMultiple: 0.95 });
  x.text("l2", "Просто още не го е включило.", { x: 0.75, y: 3.35, w: 6.4, h: 0.6, size: 28, font: F.l, color: C.amber });
  x.shape("qr", pres.ShapeType.roundRect, { x: 0.75, y: 4.6, w: 1.65, h: 1.65, rectRadius: 0.12, fill: { color: "FFFFFF" }, line: { type: "none" } });
  x.image("qr", { path: A.qr, x: 0.83, y: 4.68, w: 1.49, h: 1.49, altText: "QR код към swarmrelay.duckdns.org" });
  x.text("qr", [{ text: "Опитайте сами", options: { bold: true, breakLine: true, color: C.text } }, { text: "swarmrelay.duckdns.org", options: { color: C.amber, breakLine: true } }, { text: "Отворен код · GPL-3.0", options: { color: C.muted } }], { x: 2.65, y: 4.75, w: 4.4, h: 1.3, size: 17, lineSpacingMultiple: 1.25 });
  x.anim("auto", [
    { g: "glow", fx: "fade", dur: 1800, delay: 0 },
    ...ringOrder(100, 120),
    { g: "kicker", fx: "fade", dur: 700, delay: 400 },
    { g: "l1", fx: "float", dur: 1000, delay: 550 },
    { g: "l2", fx: "float", dur: 1000, delay: 1500 },
    { g: "qr", fx: "float", dur: 900, delay: 2200 },
  ]);
  x.notes();
}

// ================================================================= SECTION: Резерв за въпросите
setSection("Резерв за въпросите");

const RESERVE = [
  "Защо не BOINC?",
  "Еднакъв ли е резултатът навсякъде?",
  "Помагат ли устройствата на разписанието?",
  "Колко устройства издържа координаторът?",
  "Изпитано ли е в истински кабинет?",
  "Колко бързо е едно устройство?",
  "Не прегряват ли телефоните?",
  "Как се сравняват отговори на езиков модел?",
  "REST програмният интерфейс",
  "Какво следва?",
  "Какво още не е готово? Разхищение ли е?",
  "Как задачата става части и отговор?",
  "Издържа ли 12 часа без прекъсване?",
  "Безопасен ли е агентът в приложението?",
];

// 15 — Reserve index
{
  const x = newSlide(L("plain"), { transition: { type: "fade", dur: 700 }, hidden: true });
  x.eyebrow("РЕЗЕРВ", C.muted);
  x.title("Въпроси");
  RESERVE.forEach((q, i) => {
    const cx = 0.75 + (i % 2) * 6.05, cy = 2.1 + Math.floor(i / 2) * 0.62;
    x.shape(`r${i}`, pres.ShapeType.roundRect, { x: cx, y: cy, w: 5.8, h: 0.52, rectRadius: 0.1, fill: { color: C.card }, line: { color: C.line, width: 1 } });
    x.text(`r${i}`, String(MAIN + 2 + i), { x: cx + 0.22, y: cy, w: 0.7, h: 0.52, size: 20, font: F.l, color: C.amber, valign: "middle" });
    x.text(`r${i}`, q, { x: cx + 0.9, y: cy, w: 4.75, h: 0.52, size: 15, valign: "middle" });
  });
  if (2.1 + Math.floor((RESERVE.length - 1) / 2) * 0.62 + 0.52 > 6.5) fail("reserve index overflows");
  x.text("hint", "Въведете номера на слайда и натиснете Enter.", { x: 0.75, y: 6.6, w: 8, h: 0.3, size: 12, color: C.faint });
  x.notes();
}

// 16 — Why not BOINC
{
  const x = newSlide(L("plain"), { transition: { type: "fade", dur: 700 }, hidden: true });
  x.reserveEyebrow();
  x.title("Защо не BOINC?");
  const rows = [
    ["Включване", "Отваряне на страница или QR код", "Инсталиране с права на администратор"],
    ["Устройства", "Всеки браузър: заключени училищни компютри, телефони", "Устройства, на които може да се инсталира"],
    ["Изчисляване", "WebGPU и WebAssembly в браузъра", "Собствен клиент за процесор и видеокарта"],
    ["Задачи", "На самото училище: разписание, обучение, собствени програми", "Големи научни проекти"],
    ["Проверка", "Две копия, контролни части, репутация", "Повтаряне и репутация (Anderson, 2020)"],
  ];
  const tbl = [
    [
      { text: "", options: { fill: { color: C.bg } } },
      { text: "Рояк", options: { bold: true, color: C.amber, fill: { color: C.bg } } },
      { text: "BOINC, Folding@home", options: { bold: true, color: C.muted, fill: { color: C.bg } } },
    ],
    ...rows.map((r) => [
      { text: r[0], options: { bold: true, color: C.text } },
      { text: r[1], options: { color: C.text } },
      { text: r[2], options: { color: C.muted } },
    ]),
  ];
  x.s.addTable(tbl, {
    x: 0.75, y: 2.3, w: 11.85, colW: [2.2, 4.85, 4.8], rowH: 0.68, fontFace: F.h, fontSize: 15,
    fill: { color: C.card }, border: { type: "solid", pt: 0.75, color: C.line }, valign: "middle", margin: [0.06, 0.15, 0.06, 0.15],
    objectName: "tbl",
  });
  x.notes();
}

// 17 — Determinism
{
  const x = newSlide(L("blue"), { transition: { type: "fade", dur: 700 }, hidden: true });
  x.reserveEyebrow();
  x.title("Еднакво до последния бит.\nНа всяка видеокарта.");
  const browsers = [["Chrome", "Tint"], ["Edge", "Tint"], ["Safari", "WebKit"], ["Firefox", "naga"]];
  browsers.forEach(([b, c], i) => {
    const y = 2.75 + i * 0.85;
    x.shape(`br${i}`, pres.ShapeType.roundRect, { x: 0.75, y, w: 2.75, h: 0.66, rectRadius: 0.1, fill: { color: C.card }, line: { color: C.line, width: 1 } });
    x.text(`br${i}`, b, { x: 0.98, y, w: 1.4, h: 0.66, size: 17, bold: true, valign: "middle" });
    x.text(`br${i}`, c, { x: 2.2, y, w: 1.15, h: 0.66, size: 13, color: C.muted, valign: "middle", align: "right" });
    const ly = y + 0.33;
    x.shape(`br${i}`, pres.ShapeType.line, { x: 3.55, y: Math.min(ly, 3.85), w: 0.9, h: Math.max(Math.abs(3.85 - ly), 0.001), line: { color: C.blue, width: 1.25, transparency: 30 }, flipV: ly > 3.85 });
  });
  x.shape("same", pres.ShapeType.roundRect, { x: 4.45, y: 3.4, w: 2.15, h: 0.9, rectRadius: 0.12, fill: { color: "0E1A2A" }, line: { color: C.blue, width: 1.5 } });
  x.text("same", "Един и същ\nрезултат", { x: 4.45, y: 3.4, w: 2.15, h: 0.9, size: 15, bold: true, align: "center", valign: "middle", lineSpacingMultiple: 0.95 });
  x.text("cap", "Три компилатора на шейдъри, една видеокарта (Apple M1 Max)", { x: 0.75, y: 6.2, w: 6, h: 0.3, size: 12, color: C.faint });
  const why = [
    ["layers", "Целочислена аритметика", "Невронните мрежи и разписанията се смятат с цели числа — няма закръгляне, което да се различава."],
    ["key", "Случайни числа от брояч", "Всяка проба знае своите случайни числа, на всяко устройство, без общо състояние."],
  ];
  for (let i = 0; i < 2; i++) {
    const y = 2.5 + i * 1.42;
    x.shape(`why${i}`, pres.ShapeType.ellipse, { x: 7.25, y, w: 0.56, h: 0.56, fill: { color: C.blue, transparency: 84 }, line: { type: "none" } });
    await x.icon(`why${i}`, why[i][0], { x: 7.37, y: y + 0.12, size: 0.32, color: C.blue });
    x.text(`why${i}`, why[i][1], { x: 8.05, y: y + 0.02, w: 4.55, h: 0.4, size: 19, bold: true });
    x.text(`why${i}`, why[i][2], { x: 8.05, y: y + 0.44, w: 4.55, h: 0.75, size: 15, color: C.muted, lineSpacingMultiple: 1.05 });
  }
  x.text("rngH", "ИЗМЕРИХ И ГЕНЕРАТОРА", { x: 7.25, y: 5.3, w: 5, h: 0.28, size: 12, bold: true, color: C.muted, charSpacing: 2 });
  x.shape("rng1", pres.ShapeType.roundRect, { x: 7.25, y: 5.68, w: 2.6, h: 0.72, rectRadius: 0.1, fill: { color: "2A1213" }, line: { color: C.red, width: 1 } });
  x.text("rng1", [{ text: "z = +7,8", options: { bold: true, color: C.red, breakLine: true } }, { text: "отместен → отхвърлен", options: { color: C.muted, fontSize: 12 } }], { x: 7.4, y: 5.72, w: 2.4, h: 0.66, size: 15, valign: "middle" });
  x.shape("rng2", pres.ShapeType.roundRect, { x: 10.0, y: 5.68, w: 2.6, h: 0.72, rectRadius: 0.1, fill: { color: "0F2419" }, line: { color: C.green, width: 1 } });
  x.text("rng2", [{ text: "z = +0,4", options: { bold: true, color: C.green, breakLine: true } }, { text: "избран, 400 пускания", options: { color: C.muted, fontSize: 12 } }], { x: 10.15, y: 5.72, w: 2.4, h: 0.66, size: 15, valign: "middle" });
  x.anim("auto", [
    ...[0, 1, 2, 3].map((i) => ({ g: `br${i}`, fx: "left", dur: 700, delay: 200 + i * 150 })),
    { g: "same", fx: "zoom", dur: 800, delay: 1000 },
    { g: "cap", fx: "fade", dur: 600, delay: 1300 },
    { g: "why0", fx: "float", dur: 800, delay: 1400 },
    { g: "why1", fx: "float", dur: 800, delay: 1650 },
    { g: "rngH", fx: "fade", dur: 600, delay: 2000 },
    { g: "rng1", fx: "float", dur: 700, delay: 2150 },
    { g: "rng2", fx: "float", dur: 700, delay: 2450 },
  ]);
  x.notes();
}

// 18 — Timetable: more searches, better timetables
{
  const x = newSlide(L("plain"), { transition: { type: "fade", dur: 700 }, hidden: true });
  x.reserveEyebrow();
  x.title("Повече търсения — по-добро разписание");
  x.chart("tt", pres.ChartType.line, [
    { name: "40 паралелки", labels: ["1", "2", "4", "8", "16", "32"], values: [60, 35, 35, 35, 35, 35] },
    { name: "60 паралелки", labels: ["1", "2", "4", "8", "16", "32"], values: [150, 150, 150, 125, 125, 125] },
  ], {
    x: 0.6, y: 2.2, w: 8.2, h: 4.4, chartColors: [C.amber, C.blue], lineSize: 3, lineDataSymbol: "circle", lineDataSymbolSize: 9,
    showValue: true, dataLabelPosition: "t", dataLabelColor: C.text, dataLabelFontSize: 12, dataLabelFontFace: F.h,
    catAxisLabelColor: C.muted, catAxisLabelFontSize: 12, catAxisLabelFontFace: F.h, catAxisTitle: "брой търсения (по едно на устройство)", showCatAxisTitle: true, catAxisTitleColor: C.muted, catAxisTitleFontSize: 12,
    valAxisLabelColor: C.muted, valAxisLabelFontSize: 11, valAxisLabelFontFace: F.h, valAxisMinVal: 0, valAxisMaxVal: 175,
    valGridLine: { color: "26262B", size: 0.75 }, catGridLine: { style: "none" },
    showLegend: true, legendPos: "b", legendColor: C.text, legendFontSize: 13, legendFontFace: F.h,
    showTitle: true, title: "Най-добра цена (по-малко е по-добре), 2 милиона стъпки на търсене", titleColor: C.muted, titleFontSize: 12, titleFontFace: F.h,
  });
  x.text("side", "Всяко търсене е различно, а координаторът пази най-доброто. Цената брои меките правила (прозорци, желания); всички намерени разписания са валидни.", { x: 9.2, y: 2.5, w: 3.4, h: 2.4, size: 16, color: C.muted, lineSpacingMultiple: 1.1 });
  x.text("side2", "Едно търсене на 40 паралелки: 0,40 s на едно ядро (0,49 s на M1 Max) — с еднакви цени.", { x: 9.2, y: 5.0, w: 3.4, h: 1.2, size: 14, color: C.faint, lineSpacingMultiple: 1.1 });
  x.notes();
}

// 19 — Coordinator capacity
{
  const x = newSlide(L("plain"), { transition: { type: "fade", dur: 700 }, hidden: true });
  x.reserveEyebrow();
  x.title("Капацитет на координатора");
  x.chart("cap", pres.ChartType.bar, [{ name: "Резултата в секунда", labels: ["10", "100", "300", "1 000"], values: [508, 564, 718, 841] }], {
    x: 0.6, y: 2.2, w: 7.2, h: 4.3, chartColors: [C.amber], barGapWidthPct: 60,
    showValue: true, dataLabelPosition: "outEnd", dataLabelColor: C.text, dataLabelFontSize: 13, dataLabelFontFace: F.h,
    catAxisLabelColor: C.muted, catAxisLabelFontSize: 13, catAxisLabelFontFace: F.h, catAxisTitle: "устройства, които отговарят веднага (най-тежкият случай)", showCatAxisTitle: true, catAxisTitleColor: C.muted, catAxisTitleFontSize: 12,
    valAxisHidden: true, valAxisMinVal: 0, valAxisMaxVal: 1000, valGridLine: { style: "none" }, catGridLine: { style: "none" },
    showLegend: false, showTitle: true, title: "Резултата в секунда, 0 отпаднали при всяко натоварване", titleColor: C.muted, titleFontSize: 12, titleFontFace: F.h,
  });
  const facts = [
    ["930–980", "резултата/s при 1 000 устройства с части от 1 s (идеално: 1 000)"],
    ["1 000–1 100", "резултата/s при насищане"],
    ["Таван", "заключването на реда на задачата при всяко завършване, не процесорът — затова частите носят секунди работа"],
  ];
  facts.forEach(([n, l], i) => {
    const y = 2.4 + i * 1.35;
    x.text(`f${i}`, n, { x: 8.3, y, w: 4.3, h: 0.6, size: 30, font: F.l, color: i === 2 ? C.text : C.amber });
    x.text(`f${i}`, l, { x: 8.3, y: y + 0.6, w: 4.3, h: 0.7, size: 13.5, color: C.muted });
  });
  x.notes();
}

// 20 — The school lab
{
  const x = newSlide(L("bottomLeft"), { transition: { type: "fade", dur: 700 }, hidden: true });
  x.reserveEyebrow();
  x.title("13 стари компютъра.\nЕдин училищен кабинет.");
  for (let i = 0; i < 13; i++) x.hex(PC(i), { cx: 0.97 + i * 0.5, cy: 2.75, r: 0.2, fill: C.blue, t: 10 });
  x.text("sub", "Intel i3 от 2011–2012 г., без WebGPU — изчисляват на процесора. 4 ноември 2026 г.", { x: 7.65, y: 2.6, w: 5.0, h: 0.6, size: 14, color: C.muted });
  const stats = [
    ["70", " s", "картина 1920×1080 с 1 024 проби на пиксел: 2,1 милиарда светлинни пътя, 0 разминавания"],
    ["91", " s", "672 обучения на невронни мрежи, с еднаква класация на всеки компютър"],
    ["93,7", " %", "точност на най-добрата от 240 мрежи върху непознати ръкописни цифри (MNIST); всички 240 за 112 s"],
  ];
  stats.forEach(([n, u, l], i) => {
    const cx = 0.75 + i * 4.1;
    x.text(`st${i}`, [{ text: n }, { text: u, options: { color: C.amber, fontSize: 40 } }], { x: cx, y: 3.45, w: 3.8, h: 1.35, size: 84, font: F.l, color: C.text });
    x.text(`st${i}`, l, { x: cx, y: 4.85, w: 3.55, h: 1.3, size: 16, color: C.muted, lineSpacingMultiple: 1.08 });
  });
  x.anim("auto", [
    { g: "sub", fx: "fade", dur: 700, delay: 300 },
    ...[0, 1, 2].map((i) => ({ g: `st${i}`, fx: "float", dur: 900, delay: 600 + i * 260 })),
  ]);
  x.notes();
}

// 21 — Scale: the 13 cells sink into a field of a thousand
{
  const x = newSlide(L("blue"), { transition: { type: "fade", dur: 700 }, hidden: true });
  x.reserveEyebrow();
  x.title("От един телефон до хиляда устройства.");
  x.chart("bench", pres.ChartType.bar, [{
    name: "Милиарда проби за π в секунда",
    labels: ["Компютър в кабинета (i3, процесор)", "Телефон (Adreno 642L)", "MacBook M1 Max · Chrome", "MacBook M1 Max · Safari (WebKit)"],
    values: [0.37, 0.8, 4.13, 7.41],
  }], {
    x: 0.6, y: 2.2, w: 6.4, h: 4.2, barDir: "bar", chartColors: [C.amber],
    showValue: true, dataLabelPosition: "outEnd", dataLabelColor: C.text, dataLabelFontSize: 13, dataLabelFontFace: F.h, dataLabelFormatCode: "0.00",
    catAxisLabelColor: C.muted, catAxisLabelFontSize: 12, catAxisLabelFontFace: F.h, catAxisOrientation: "maxMin", catAxisLineShow: false,
    valAxisHidden: true, valAxisMinVal: 0, valAxisMaxVal: 9, valGridLine: { style: "none" }, catGridLine: { style: "none" },
    barGapWidthPct: 55, showLegend: false, showTitle: true, title: "Милиарда проби за π в секунда, едно устройство", titleColor: C.muted, titleFontSize: 12, titleFontFace: F.h,
  });
  const fw = 5.3, fh = fw * (SIZES.hexfield[1] / SIZES.hexfield[0]);
  x.image("field", { path: A.hexfield, x: 7.35, y: 2.2, w: fw, h: fh, transparency: 35, altText: "Хиляда клетки: хиляда симулирани устройства" });
  for (let i = 0; i < 13; i++) x.hex(PC(i), { cx: 7.48 + (i % 7) * 0.1395 * 1.5, cy: 2.33 + Math.floor(i / 7) * 0.121 * 2 + (i % 2 ? 0.06 : 0), r: 0.06, fill: C.blue, t: 0 });
  x.text("big", "1 000", { x: 7.35, y: 4.8, w: 5.3, h: 1.0, size: 64, font: F.l, color: C.text });
  x.text("big", "симулирани устройства едновременно: ~1 000 резултата в секунда, 0 отпаднали", { x: 7.35, y: 5.75, w: 5.3, h: 0.65, size: 15, color: C.muted });
  x.text("net", "Публичен адрес: ~20 MB/s ≈ 35 телефона на пълна скорост", { x: 7.35, y: 6.42, w: 5.3, h: 0.3, size: 12.5, color: C.amber });
  x.anim("auto", [
    { g: "bench", fx: "wipe", dur: 1200, delay: 300 },
    { g: "field", fx: "fade", dur: 1500, delay: 400 },
    { g: "big", fx: "float", dur: 900, delay: 1100 },
    { g: "net", fx: "fade", dur: 700, delay: 1600 },
  ]);
  x.notes();
}

// 22 — Contributor power, measured on a phone
{
  const x = newSlide(L("plain"), { transition: { type: "fade", dur: 700 }, hidden: true });
  x.reserveEyebrow();
  x.title("Мощността, измерена на телефон");
  x.chart("pw", pres.ChartType.bar, [{ name: "Дял от времето в изчисление", labels: ["25 %", "50 %", "75 % (по подразбиране)", "100 %"], values: [25, 50, 79, 98] }], {
    x: 0.6, y: 2.2, w: 7.4, h: 4.3, chartColors: [C.amber], barGapWidthPct: 60,
    showValue: true, dataLabelPosition: "outEnd", dataLabelColor: C.text, dataLabelFontSize: 13, dataLabelFontFace: F.h, dataLabelFormatCode: '0" %"',
    catAxisLabelColor: C.muted, catAxisLabelFontSize: 13, catAxisLabelFontFace: F.h, catAxisTitle: "избрана мощност", showCatAxisTitle: true, catAxisTitleColor: C.muted, catAxisTitleFontSize: 12,
    valAxisHidden: true, valAxisMinVal: 0, valAxisMaxVal: 110, valGridLine: { style: "none" }, catGridLine: { style: "none" },
    showLegend: false, showTitle: true, title: "Дял от времето, в което телефонът изчислява (Nothing Phone (1))", titleColor: C.muted, titleFontSize: 12, titleFontFace: F.h,
  });
  const facts = [
    ["10,6 min", "под пълно натоварване, без забавяне: 332 ms на част от първата до последната минута"],
    ["36–37 °C", "видеокартата през цялото време (на зарядно)"],
    ["< 30 %", "батерия: устройството спира само (Chrome и Edge)"],
  ];
  facts.forEach(([n, l], i) => {
    const y = 2.4 + i * 1.35;
    x.text(`f${i}`, n, { x: 8.5, y, w: 4.1, h: 0.6, size: 30, font: F.l, color: C.amber });
    x.text(`f${i}`, l, { x: 8.5, y: y + 0.6, w: 4.1, h: 0.7, size: 13.5, color: C.muted });
  });
  x.notes();
}

// 23 — Comparing language-model answers
{
  const x = newSlide(L("plain"), { transition: { type: "fade", dur: 700 }, hidden: true });
  x.reserveEyebrow();
  x.title("Как се сравняват отговори на езиков модел");
  const nums = [
    ["50 / 50", "еднакви отговора: Chrome и Edge (един компилатор)"],
    ["34 / 50", "еднакви: Chrome и Safari на същата видеокарта"],
    ["≤ 0,31", "разликата при всяко разделяне: почти равен избор, никога на първия токен"],
  ];
  nums.forEach(([n, l], i) => {
    const cx = 0.75 + i * 4.05;
    x.text(`n${i}`, n, { x: cx, y: 2.35, w: 3.8, h: 0.95, size: 50, font: F.l, color: C.amber });
    x.text(`n${i}`, l, { x: cx, y: 3.3, w: 3.6, h: 0.8, size: 15, color: C.muted });
  });
  x.shape("rule", pres.ShapeType.roundRect, { x: 0.75, y: 4.45, w: 11.85, h: 1.9, rectRadius: 0.14, fill: { color: C.card }, line: { color: C.line, width: 1 } });
  x.text("rule", [
    { text: "Правилото: ", options: { bold: true, color: C.text } },
    { text: "два отговора са еднакви до токен, който и двете устройства са избрали с разлика под 0,5 между първия и втория вариант — но не на първия токен. С точно съвпадение честен iPhone и честен телефон с Android щяха да се разминават в една трета от въпросите. При това правило и 150-те честни двойки съвпадат, а телефонът и лаптопът — в 30 от 30.", options: { color: C.muted } },
  ], { x: 1.05, y: 4.6, w: 11.25, h: 1.6, size: 15.5, valign: "middle", lineSpacingMultiple: 1.1 });
  x.notes();
}

// 24 — The REST API
{
  const x = newSlide(L("plain"), { transition: { type: "fade", dur: 700 }, hidden: true });
  x.reserveEyebrow();
  x.title("REST програмен интерфейс");
  const groups = [
    ["Задачи", ["POST /api/jobs", "GET  /api/jobs/{id}", "POST /api/jobs/{id}/cancel", "GET  /api/stats"]],
    ["Мрежи", ["GET  /api/networks", "GET  /api/networks/{id}/devices", "POST /api/networks/{id}/invites", "GET  /api/networks/{id}/members"]],
    ["Профили и администрация", ["POST  /api/auth/login", "GET   /api/me", "GET   /api/admin/flags", "PATCH /api/admin/flags/{key}"]],
    ["WebSocket", ["/ws/worker", "/ws/networks/{id}/live", "/ws/join/{code}/summary", "/ws/dashboard"]],
  ];
  groups.forEach(([head, lines], i) => {
    const cx = 0.75 + (i % 2) * 6.05, cy = 2.2 + Math.floor(i / 2) * 2.05;
    x.shape(`g${i}`, pres.ShapeType.roundRect, { x: cx, y: cy, w: 5.8, h: 1.9, rectRadius: 0.12, fill: { color: C.card }, line: { color: C.line, width: 1 } });
    x.text(`g${i}`, head, { x: cx + 0.28, y: cy + 0.2, w: 5.2, h: 0.35, size: 15, bold: true, color: i === 3 ? C.blue : C.amber });
    x.text(`g${i}`, lines.join("\n"), { x: cx + 0.28, y: cy + 0.62, w: 5.3, h: 1.25, size: 13.5, font: "Menlo", color: C.text, lineSpacingMultiple: 1.12 });
  });
  x.text("foot", "OpenAPI 3.1 от самия код на /docs/api: 55 маршрута, с проба от браузъра. Тест проверява, че всеки е описан.", { x: 0.75, y: 6.45, w: 11.85, h: 0.3, size: 12.5, color: C.faint });
  x.notes();
}

// 25 — Roadmap
{
  const x = newSlide(L("bottomLeft"), { transition: { type: "fade", dur: 700 }, hidden: true });
  x.reserveEyebrow();
  x.title("Следващите стъпки");
  x.shape("line", pres.ShapeType.line, { x: 0.89, y: 3.0, w: 11.4, h: 0, line: { color: C.line, width: 2 } });
  x.shape("done", pres.ShapeType.line, { x: 0.89, y: 3.0, w: 6.1, h: 0, line: { color: C.amber, width: 2.5 } });
  const steps = [
    ["Окт – ное 2026", "Първи етап", "Координатор, проверка, мрежи, разписания, невронни мрежи, собствени програми, езиков модел, изпитване в кабинет."],
    ["Дек 2026", "Втори етап", "Приложение за Windows, macOS и Linux; TLS 1.3 навсякъде; търсене в ДНК и белтъци; код с ИИ, проверен с тестове; вход за ИИ агенти."],
    ["Яну 2027", "Кабинетът", "Реалното свободно време на компютрите; голям модел, разделен между тях, срещу записан праг."],
    ["Фев – апр 2027", "Наука и мащаб", "Молекулно докинг, пакетни инженерни пресмятания, няколко училища."],
  ];
  steps.forEach(([when, head, body], i) => {
    const cx = 0.75 + i * 3.05;
    x.hex(`n${i}`, { cx: cx + 0.14, cy: 3.0, r: 0.15, fill: i <= 1 ? C.amber : C.card2, t: 0, line: i <= 1 ? null : C.amber, lineW: 1.5 });
    x.text(`n${i}`, when, { x: cx, y: 3.4, w: 2.8, h: 0.35, size: 14, bold: true, color: C.amber });
    x.text(`n${i}`, head, { x: cx, y: 3.8, w: 2.8, h: 0.45, size: 21, bold: true });
    x.text(`n${i}`, body, { x: cx, y: 4.35, w: 2.75, h: 1.9, size: 15, color: C.muted, lineSpacingMultiple: 1.08 });
  });
  x.anim("auto", [
    { g: "line", fx: "wipe", dur: 1200, delay: 200 },
    { g: "done", fx: "wipe", dur: 900, delay: 700 },
    ...[0, 1, 2, 3].map((i) => ({ g: `n${i}`, fx: "float", dur: 800, delay: 600 + i * 300 })),
  ]);
  x.notes();
}

// 26 — Honest limits and energy
{
  const x = newSlide(L("plain"), { transition: { type: "fade", dur: 700 }, hidden: true });
  x.reserveEyebrow();
  x.title("Какво още предстои");
  const todo = [
    ["Кривата на ускорението в кабинета", "измерена е с 8 еднакви виртуални устройства (7,8×); в кабинета предстои"],
    ["iPhone", "Safari с WebGPU на истински телефон"],
    ["Данни на истинско училище", "разписанието върху плана на заместник-директор и върху XHSTT"],
  ];
  todo.forEach(([h, b], i) => {
    const y = 2.35 + i * 0.95;
    x.shape(`t${i}`, pres.ShapeType.ellipse, { x: 0.75, y: y + 0.08, w: 0.2, h: 0.2, fill: { color: C.card2 }, line: { color: C.amber, width: 1.5 } });
    x.text(`t${i}`, [{ text: h, options: { bold: true, breakLine: true } }, { text: b, options: { color: C.muted, fontSize: 14 } }], { x: 1.2, y, w: 6.0, h: 0.85, size: 17 });
  });
  x.shape("en", pres.ShapeType.roundRect, { x: 7.75, y: 2.35, w: 4.85, h: 3.6, rectRadius: 0.14, fill: { color: "0F2419" }, line: { color: "1F5A3A", width: 1 } });
  await x.icon("en", "leaf", { x: 8.05, y: 2.65, size: 0.42, color: C.green });
  x.text("en", "Разхищение на ток ли е?", { x: 8.05, y: 3.25, w: 4.3, h: 0.45, size: 19, bold: true });
  x.text("en", "Рояк използва компютри, които вече са включени: по подразбиране на 75 % мощност и само в работното време, което мрежата е задала. Телефонът спира сам под 30 % батерия.", { x: 8.05, y: 3.8, w: 4.3, h: 2.0, size: 15, color: C.muted, lineSpacingMultiple: 1.1 });
  x.notes();
}

// 27 — From a job to an answer: the template
{
  const x = newSlide(L("topRight"), { transition: { type: "fade", dur: 700 }, hidden: true });
  x.reserveEyebrow();
  x.title("Как задачата става части и отговор");
  const steps = [
    ["layers", "Разделя", "split", "Параметрите стават малки части по ред: серия проби, плочка от картина, търсене на разписание."],
    ["clock", "Дава под наем", "опашка в PostgreSQL", "Устройство взима част за ограничено време. Замлъкне ли, частта се връща в опашката за друго."],
    ["check", "Проверява", "validate_output · agree", "Проверка за форма и смисъл. Две копия на една част трябва да съвпаднат: точно или в допустима разлика."],
    ["target", "Сглобява", "aggregate", "Щом всички части са потвърдени, отговорът се събира по ред: оценка на π, картина, разписание."],
  ];
  for (let i = 0; i < steps.length; i++) {
    const [ic, head, label, body] = steps[i];
    const cx = 0.75 + i * 3.05;
    await card(cx, { g: `st${i}`, ctx: x, y: 2.2, w: 2.7, h: 3.5, icon: ic, head, body, num: String(i + 1), headSize: 19, bodySize: 13.5 });
    x.text(`st${i}`, label, { x: cx + 0.3, y: 5.28, w: 2.2, h: 0.3, size: 11.5, font: i === 1 ? F.h : "Menlo", color: i === 1 ? C.muted : C.amber });
    if (i < steps.length - 1) {
      x.shape(`ar${i}`, pres.ShapeType.line, { x: cx + 2.76, y: 3.9, w: 0.23, h: 0, line: { color: C.amber, width: 2, endArrowType: "triangle" } });
    }
  }
  x.shape("tpl", pres.ShapeType.roundRect, { x: 0.75, y: 5.9, w: 11.85, h: 0.8, rectRadius: 0.12, fill: { color: "18140D" }, line: { color: C.amber, width: 1 } });
  x.text("tpl", [
    { text: "Десет шаблона: ", options: { bold: true, color: C.text } },
    { text: "π, картина, невронна мрежа, разписание, езиков модел, ДНК и белтъци, тестове на Python, код с ИИ, заявки на ИИ агенти, собствена програма. Наемите и проверката са общи.", options: { color: C.muted } },
  ], { x: 1.05, y: 5.9, w: 11.25, h: 0.8, size: 14.5, valign: "middle", lineSpacingMultiple: 1.05 });
  x.anim("auto", [
    ...[0, 1, 2, 3].map((i) => ({ g: `st${i}`, fx: "float", dur: 800, delay: 300 + i * 300 })),
    ...[0, 1, 2].map((i) => ({ g: `ar${i}`, fx: "wipe", dur: 500, delay: 700 + i * 300 })),
    { g: "tpl", fx: "float", dur: 800, delay: 1700 },
  ]);
  x.notes();
}

// 28 — Twelve hours without a break (spec 0026)
{
  const x = newSlide(L("plain"), { transition: { type: "fade", dur: 700 }, hidden: true });
  x.reserveEyebrow();
  x.title("12 часа без прекъсване");
  const facts = [
    ["200 405", "части на 5 компютъра: King, MacBook, ThinkPad, сървърът и офис компютър с Windows 11 от 2014 г."],
    ["359 / 360", "задачи завършени: π, картини, невронни мрежи, ДНК, тестове на Python, код с ИИ, разписания"],
    ["8 / 8", "измамници блокирани до 12 s; нито едно честно устройство"],
  ];
  facts.forEach(([n, l], i) => {
    const y = 2.25 + i * 1.3;
    x.text(`f${i}`, n, { x: 0.75, y, w: 3.2, h: 0.7, size: 36, font: F.l, color: i === 0 ? C.amber : C.text });
    x.text(`f${i}`, l, { x: 4.0, y: y + 0.05, w: 3.6, h: 0.8, size: 13.5, color: C.muted, valign: "middle", lineSpacingMultiple: 1.04 });
  });
  x.shape("story", pres.ShapeType.roundRect, { x: 7.95, y: 2.25, w: 4.65, h: 2.6, rectRadius: 0.12, fill: { color: "1F1A10" }, line: { color: "5A4419", width: 1 } });
  await x.icon("story", "alert", { x: 8.25, y: 2.5, size: 0.38 });
  x.text("story", [
    { text: "Пропадналата задача. ", options: { bold: true, color: C.text } },
    { text: "Игра на King зае видеопаметта и моделът не се зареди. Поправено по време на теста: такова устройство вече не получава частите на задачата и те отиват при другите. След това — нито една грешка.", options: { color: C.muted } },
  ], { x: 8.25, y: 3.0, w: 4.1, h: 1.8, size: 13.5, valign: "top", lineSpacingMultiple: 1.05 });
  x.shape("open", pres.ShapeType.roundRect, { x: 7.95, y: 5.05, w: 4.65, h: 1.0, rectRadius: 0.12, fill: { color: C.card }, line: { color: C.line, width: 1 } });
  x.text("open", [
    { text: "Паметта на координатора: ", options: { bold: true, color: C.text } },
    { text: "растеше с ~5 MB на час. Причината е намерена и поправена: равна за час под натоварване.", options: { color: C.muted } },
  ], { x: 8.2, y: 5.05, w: 4.25, h: 1.0, size: 13.5, valign: "middle", lineSpacingMultiple: 1.05 });
  x.text("strag", [
    { text: "Бавен компютър в края на задача: ", options: { bold: true, color: C.text } },
    { text: "копие на частта му отива на свободен компютър — 11,5 s вместо 60,1 s.", options: { color: C.muted } },
  ], { x: 0.75, y: 6.2, w: 11.85, h: 0.45, size: 14, valign: "middle" });
  x.notes();
}

// 29 — The app's coding agent: what keeps it safe (specs 0031, 0032)
{
  const x = newSlide(L("plain"), { transition: { type: "fade", dur: 700 }, hidden: true });
  x.reserveEyebrow();
  x.title("Агентът в приложението");
  const rows = [
    ["lock", "Само в папката на проекта", "Път извън нея, „..“ и връзка, която води навън, се отказват. Командите тръгват в папката, с ограничение от 120 s."],
    ["check", "Пита, преди да промени", "Три режима: „Питай“ за всяка промяна и команда, „Редакции“ само за команди, „Авто“. „Спри“ прекъсва веднага."],
    ["stop", "Всяка промяна се връща", "Пази стария текст на всеки файл: „Върни промяната“ за една, „Върни всичко“ за целия разговор."],
    ["users", "Само за администратори", "Само в частна мрежа: моделът е на компютрите на училището или екипа. Входът е с профила от сайта, сесията е в ключодържателя."],
  ];
  rows.forEach(([icon, head, body], i) => {
    const cx = 0.75 + (i % 2) * 6.05, cy = 2.2 + Math.floor(i / 2) * 2.0;
    x.shape(`ag${i}`, pres.ShapeType.roundRect, { x: cx, y: cy, w: 5.8, h: 1.75, rectRadius: 0.12, fill: { color: C.card }, line: { color: C.line, width: 1 } });
    x.shape(`ag${i}`, pres.ShapeType.ellipse, { x: cx + 0.3, y: cy + 0.3, w: 0.52, h: 0.52, fill: { color: C.amber, transparency: 84 }, line: { type: "none" } });
    x.text(`ag${i}`, head, { x: cx + 1.0, y: cy + 0.3, w: 4.6, h: 0.4, size: 17, bold: true });
    x.text(`ag${i}`, body, { x: cx + 1.0, y: cy + 0.75, w: 4.6, h: 0.9, size: 13.5, color: C.muted, lineSpacingMultiple: 1.04 });
  });
  for (let i = 0; i < 4; i++) {
    const cx = 0.75 + (i % 2) * 6.05, cy = 2.2 + Math.floor(i / 2) * 2.0;
    await x.icon(`ag${i}`, rows[i][0], { x: cx + 0.41, y: cy + 0.41, size: 0.3 });
  }
  x.text("tests", "Проверено с тестове: пътища навън, връщане, ограничения на командите, отказ и спиране на агента.", { x: 0.75, y: 6.25, w: 11.85, h: 0.4, size: 13, color: C.faint });
  x.notes();
}

// ---------------------------------------------------------------- write
if (notes.length !== SCRIPT.length) throw new Error(`script has ${SCRIPT.length} parts, deck has ${notes.length} slides`);
if (plans.length !== MAIN + 1 + RESERVE.length) throw new Error(`${plans.length} slides, expected ${MAIN} + 1 + ${RESERVE.length}`);
if (plans.slice(0, MAIN).some((p) => p.hidden) || plans.slice(MAIN).some((p) => !p.hidden)) throw new Error("slides 1–MAIN show, the rest are hidden");
const raw = await pres.write({ outputType: "nodebuffer" });
fs.writeFileSync(DECK, await animate(raw, plans, THEME));

// The script, from the same text as the speaker notes.
let md = INTRO;
SCRIPT.forEach((p, i) => {
  if (i === MAIN) md += `\n## Резерв за въпросите\n`;
  md += `\n### ${i + 1}. [${p.time}]\n\n${p.say.replace(/\[ДЕЙСТВИЕ([^\]]*)\]/g, "**[ДЕЙСТВИЕ$1]**").replace(/\n/g, "\n\n")}\n`;
});
md += OUTRO;
fs.writeFileSync(path.join(OUT_DIR, "сценарий.md"), md);
console.log(`wrote ${DECK} (${plans.length} slides) and сценарий.md`);
