// How good a language model is at the ready text tasks in Bulgarian (spec 0067): gives it the
// fixed set through a network of Royak, keeps its answers and counts what can be counted. The
// rest is for a person to read: a summary can hold every fact and still be bad.
//
//   node scripts/text-quality/measure.mjs run ADDRESS KEY chat|ai MODEL
//   node scripts/text-quality/measure.mjs count
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { TEXT_TASKS } from "../../web/src/lib/console/texts.ts";
import { Swarm } from "../../web/static/clients/swarm-client.js";

const here = new URL(".", import.meta.url);
const set = JSON.parse(readFileSync(new URL("set.json", here), "utf8"));
const answersIn = new URL("answers/", here);
const textOf = (item) => item.prompt ?? set.texts[item.text];
const words = (text) =>
  text.match(/[\p{L}\p{N}]+(?:-[\p{L}\p{N}]+)*|[^\s\p{L}\p{N}]/gu) ?? [];

/** Words and marks to change, add or leave out to make `a` into `b`. */
function distance(a, b) {
  let row = b.map((_, i) => i + 1);
  row.unshift(0);
  for (let i = 0; i < a.length; i++) {
    const next = [i + 1];
    for (let j = 0; j < b.length; j++)
      next.push(
        Math.min(next[j] + 1, row[j + 1] + 1, row[j] + (a[i] === b[j] ? 0 : 1)),
      );
    row = next;
  }
  return row[b.length];
}

/** The share of an answer's runs of four words that stand in the text as they are. */
function copied(answer, text) {
  const runs = (w) =>
    w.slice(3).map((_, i) =>
      w
        .slice(i, i + 4)
        .join(" ")
        .toLowerCase(),
    );
  const own = runs(words(answer));
  const theirs = new Set(runs(words(text)));
  return own.length ? own.filter((r) => theirs.has(r)).length / own.length : 0;
}
const percent = (n) => `${Math.round(100 * n)} %`;
const mean = (list) => list.reduce((a, b) => a + b, 0) / list.length;

async function run(address, key, template, model) {
  const swarm = new Swarm(address, key);
  const answers = {};
  for (const task of TEXT_TASKS) {
    const items = set.items.filter((i) => i.task === task.id);
    if (items.length === 0) continue;
    const params = {
      model,
      prompts: items.map(textOf),
      system: task.system,
      max_new_tokens: task.tokens,
    };
    const began = Date.now();
    const job = await swarm.run(
      template,
      params,
      template === "ai" ? { quorum: 1 } : {},
    );
    await job.wait();
    const outputs = await job.outputs();
    items.forEach((item, i) => (answers[item.id] = outputs[i]));
    console.log(
      `${task.id}: ${items.length} in ${Math.round((Date.now() - began) / 1000)} s`,
    );
  }
  mkdirSync(answersIn, { recursive: true });
  const file = new URL(`${model.split("/").at(-1)}.json`, answersIn);
  writeFileSync(file, JSON.stringify({ model, answers }, null, 2) + "\n");
}

function count() {
  for (const file of readdirSync(answersIn).filter((f) =>
    f.endsWith(".json"),
  )) {
    const { model, answers } = JSON.parse(
      readFileSync(new URL(file, answersIn), "utf8"),
    );
    console.log(`\n${model}`);
    for (const task of TEXT_TASKS) {
      const items = set.items.filter((i) => i.task === task.id);
      if (items.length === 0) continue;
      const [same, long] = [[], []];
      let [had, facts, wrong, before, after] = [0, 0, 0, 0, 0];
      for (const item of items) {
        const answer = answers[item.id] ?? "";
        const says = (spelling) =>
          answer.toLowerCase().includes(spelling.toLowerCase());
        if (item.correct) {
          before += distance(words(textOf(item)), words(item.correct));
          after += distance(words(answer), words(item.correct));
          continue;
        }
        const missing = item.facts.filter((f) => !f.some(says));
        const invented = item.never.filter(says);
        had += item.facts.length - missing.length;
        same.push(copied(answer, textOf(item)));
        long.push(words(answer).length / words(textOf(item)).length);
        facts += item.facts.length;
        wrong += invented.length;
        if (missing.length || invented.length)
          console.log(
            `  ${item.id}: without ${JSON.stringify(missing)}, wrongly ${JSON.stringify(invented)}`,
          );
      }
      console.log(
        task.id === "correct"
          ? `${task.id}: ${before} mistakes in the texts, ${after} left or added`
          : `${task.id}: ${had} of ${facts} facts, ${wrong} wrong words, ` +
              `${percent(mean(same))} copied, ${percent(mean(long))} of the text's length`,
      );
    }
  }
}

const [what, ...rest] = process.argv.slice(2);
if (what === "run" && rest.length === 4) await run(...rest);
else if (what === "count") count();
else {
  console.error("run ADDRESS KEY chat|ai MODEL, or count");
  process.exit(2);
}
