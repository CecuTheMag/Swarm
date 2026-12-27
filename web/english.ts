// The site in English (spec 0049). The source is written in Bulgarian; for the English
// build every phrase in it is swapped for the one in english.json before it is compiled,
// so neither language carries the other and a page needs no code of its own for this.
//
//   node english.ts            lists the phrases that have no English yet, and the ones
//                              in english.json that are no longer used
import { readFileSync, globSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { parse } from 'svelte/compiler';
import ts from 'typescript';
import type { Plugin } from 'vite';

/** What makes a text ours to translate: a letter, or a quotation mark, as in „${name}“. */
const CYRILLIC = /[А-Яа-я„]/;

/** English by file (from src/) and phrase; `{0}`, `{1}` stand for the values inside it. */
export type Dictionary = Record<string, Record<string, string>>;

/** A phrase in the source, with the pieces of code that stand inside it. */
interface Phrase {
	start: number;
	end: number;
	key: string;
	values: { start: number; end: number }[];
	/** Writes the English phrase as it must stand in the source at this place. */
	write: (english: string, values: string[]) => string;
}

const fill = (english: string, value: (i: number) => string, text: (s: string) => string) =>
	english
		.split(/\{(\d)\}/)
		.map((part, i) => (i % 2 ? value(Number(part)) : text(part)))
		.join('');

const quoted = (s: string) => `'${s.replace(/[\\']/g, '\\$&').replace(/\n/g, '\\n')}'`;
const inTemplate = (s: string) => s.replace(/[\\`]|\$\{/g, '\\$&');

type Node = { type: string; start: number; end: number; [key: string]: unknown };
const isNode = (v: unknown): v is Node =>
	typeof v === 'object' && v !== null && typeof (v as Node).type === 'string';

/** Text and the values between it, as one phrase: "Готови {0} от {1}". */
function textRun(nodes: Node[], source: string): Phrase | null {
	const first = nodes.findIndex((n) => n.type === 'Text' && CYRILLIC.test(n.raw as string));
	if (first < 0) return null;
	const values: Phrase['values'] = [];
	let key = '';
	for (const n of nodes) {
		if (n.type === 'Text') key += (n.raw as string).replace(/\s+/g, ' ');
		else key += `{${values.push({ start: n.start, end: n.end }) - 1}}`;
	}
	const start = nodes[0].start;
	const end = nodes.at(-1)!.end;
	const whole = source.slice(start, end);
	const before = nodes[0].type === 'Text' ? /^\s*/.exec(whole)![0] : '';
	const after = nodes.at(-1)!.type === 'Text' ? /\s*$/.exec(whole)![0] : '';
	return {
		start: start + before.length,
		end: end - after.length,
		key: key.trim(),
		values,
		write: (english, code) =>
			fill(
				english,
				(i) => code[i],
				(s) => s
			)
	};
}

function phrasesOfSvelte(source: string): Phrase[] {
	const found: Phrase[] = [];
	const runs = (nodes: Node[]) => {
		let run: Node[] = [];
		const flush = () => {
			const phrase = run.length > 0 ? textRun(run, source) : null;
			if (phrase) found.push(phrase);
			run = [];
		};
		for (const n of nodes) {
			if (n.type === 'Text' || n.type === 'ExpressionTag') run.push(n);
			else flush();
		}
		flush();
	};
	const visit = (node: Node) => {
		if (node.type === 'Fragment') runs(node.nodes as Node[]);
		if (node.type === 'Attribute' && Array.isArray(node.value)) runs(node.value as Node[]);
		if (node.type === 'Literal' && typeof node.value === 'string' && CYRILLIC.test(node.value)) {
			found.push({
				start: node.start,
				end: node.end,
				key: node.value,
				values: [],
				write: (english) => quoted(english)
			});
		}
		if (node.type === 'Literal' && node.value === 'bg-BG') found.push(locale(node));
		if (node.type === 'TemplateLiteral') {
			const quasis = node.quasis as (Node & { value: { cooked: string } })[];
			if (quasis.some((q) => CYRILLIC.test(q.value.cooked))) {
				found.push(
					template(
						node,
						quasis.map((q) => q.value.cooked),
						node.expressions as Node[]
					)
				);
			}
		}
		for (const [name, value] of Object.entries(node)) {
			if (name === 'css' || name === 'comments' || name === 'leadingComments') continue;
			if (Array.isArray(value)) value.filter(isNode).forEach(visit);
			else if (isNode(value)) visit(value);
		}
	};
	visit(parse(source, { modern: true }) as unknown as Node);
	return found;
}

const locale = (at: { start: number; end: number }): Phrase => ({
	start: at.start,
	end: at.end,
	key: 'bg-BG',
	values: [],
	write: () => `'en-GB'`
});

const template = (
	at: { start: number; end: number },
	texts: string[],
	values: { start: number; end: number }[]
): Phrase => ({
	start: at.start,
	end: at.end,
	key: texts.map((t, i) => t + (i < values.length ? `{${i}}` : '')).join(''),
	values: values.map(({ start, end }) => ({ start, end })),
	write: (english, code) => `\`${fill(english, (i) => `\${${code[i]}}`, inTemplate)}\``
});

function phrasesOfScript(source: string): Phrase[] {
	const file = ts.createSourceFile('x.ts', source, ts.ScriptTarget.Latest);
	const found: Phrase[] = [];
	const visit = (node: ts.Node) => {
		const at = { start: node.getStart(file), end: node.end };
		if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) {
			if (node.text === 'bg-BG') found.push(locale(at));
			else if (CYRILLIC.test(node.text)) {
				found.push({ ...at, key: node.text, values: [], write: (english) => quoted(english) });
			}
		} else if (ts.isTemplateExpression(node)) {
			const texts = [node.head.text, ...node.templateSpans.map((s) => s.literal.text)];
			if (texts.some((t) => CYRILLIC.test(t))) {
				const values = node.templateSpans.map((s) => ({
					start: s.expression.getStart(file),
					end: s.expression.end
				}));
				found.push(template(at, texts, values));
			}
		}
		ts.forEachChild(node, visit);
	};
	visit(file);
	return found;
}

/** Every phrase of a source file, outer ones before those inside their values. */
export function phrases(file: string, source: string): Phrase[] {
	if (!CYRILLIC.test(source) && !source.includes('bg-BG')) return [];
	const found = file.endsWith('.svelte') ? phrasesOfSvelte(source) : phrasesOfScript(source);
	return found.sort((a, b) => a.start - b.start || b.end - a.end);
}

/** The source of `file` in English. Throws for a phrase the dictionary does not have. */
export function translate(file: string, source: string, dictionary: Dictionary): string {
	const all = phrases(file, source);
	const english = dictionary[file] ?? {};
	const between = (start: number, end: number): string => {
		let out = '';
		let at = start;
		for (const p of all) {
			if (p.start < at || p.end > end) continue;
			const said = p.key === 'bg-BG' ? 'en-GB' : english[p.key];
			if (said === undefined) throw new Error(`${file}: no English for "${p.key}"`);
			out += source.slice(at, p.start);
			out += p.write(
				said,
				p.values.map((v) => between(v.start, v.end))
			);
			at = p.end;
		}
		return out + source.slice(at, end);
	};
	return between(0, source.length);
}

export const loadDictionary = (): Dictionary =>
	JSON.parse(readFileSync(new URL('english.json', import.meta.url), 'utf8')) as Dictionary;

/** The files of the site that can hold phrases, from `src/`. */
export const sources = () =>
	globSync('src/**/*.{svelte,ts}', { cwd: new URL('.', import.meta.url) })
		.map((f) => f.replaceAll('\\', '/').replace(/^src\//, ''))
		.filter((f) => !/\.(spec|test)\.ts$/.test(f) && !f.startsWith('lib/protocol/'))
		.sort();

/** Vite plugin: the English build. */
export function english(): Plugin {
	const dictionary = loadDictionary();
	const root = new URL('src/', import.meta.url).pathname;
	return {
		name: 'swarm:english',
		enforce: 'pre',
		transform(code, id) {
			if (!id.startsWith(root) || !/\.(svelte|ts)$/.test(id)) return;
			const file = decodeURI(id.slice(root.length));
			return { code: translate(file, code, dictionary), map: null };
		}
	};
}

/** What english.json lacks and what it no longer needs, by file. */
export function audit(dictionary = loadDictionary()) {
	const missing: Dictionary = {};
	const unused: string[] = [];
	const files = sources();
	for (const file of files) {
		const source = readFileSync(new URL(`src/${file}`, import.meta.url), 'utf8');
		const keys = new Set(
			phrases(file, source)
				.map((p) => p.key)
				.filter((k) => k !== 'bg-BG')
		);
		for (const key of keys) {
			if (dictionary[file]?.[key] === undefined) (missing[file] ??= {})[key] = '';
		}
		for (const key of Object.keys(dictionary[file] ?? {})) {
			if (!keys.has(key)) unused.push(`${file}: ${key}`);
		}
	}
	unused.push(...Object.keys(dictionary).filter((f) => !files.includes(f)));
	return { missing, unused };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
	const { missing, unused } = audit();
	console.log(JSON.stringify(missing, null, '\t'));
	for (const line of unused) console.error(`not used: ${line}`);
}
