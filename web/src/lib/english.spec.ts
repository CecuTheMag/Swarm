// The English site (spec 0049): every phrase of the source has its English, and the swap
// leaves code that still compiles.

import { readFileSync } from 'node:fs';
import { compile } from 'svelte/compiler';
import ts from 'typescript';
import { describe, expect, it } from 'vitest';
import { audit, loadDictionary, phrases, sources, translate } from '../../english.ts';

const dictionary = loadDictionary();
const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), 'utf8');
const values = (s: string) => (s.match(/\{\d\}/g) ?? []).sort();

describe('the English dictionary', () => {
	it('has every phrase of the site, and none that is gone', () => {
		// `node english.ts` in web/ lists them, ready to fill in.
		expect(audit(dictionary)).toEqual({ missing: {}, unused: [] });
	});

	it('keeps every value, and leaves Bulgarian only where it is meant', () => {
		const wrong: string[] = [];
		for (const [file, said] of Object.entries(dictionary)) {
			for (const [bg, en] of Object.entries(said)) {
				if (values(bg).join() !== values(en).join()) wrong.push(`${file}: values of "${en}"`);
				// Kept word for word: the headings and days a plan may have, the other
				// language's own name.
				if (en !== bg && /[А-Яа-я]/.test(en)) wrong.push(`${file}: "${en}"`);
				if (en.trim() === '') wrong.push(`${file}: nothing for "${bg}"`);
			}
		}
		expect(wrong).toEqual([]);
	});
});

describe('the swap', () => {
	const swap = (file: string, source: string, said: Record<string, string>) =>
		translate(file, source, { [file]: said });

	it('changes text, attributes, strings and templates, not comments or patterns', () => {
		const source = `<script lang="ts">
	// Коментар.
	const n = 2;
	const say = n === 1 ? 'един' : \`\${n} броя „\${n > 1 ? 'много' : 'малко'}“\`;
	const is = /броя/.test(say);
	const at = new Date(0).toLocaleString('bg-BG');
</script>
<!-- Бележка. -->
<p title="Общо {n}">  Има {n}
	неща <b>тук</b>.</p>{at}{is}`;
		const out = swap('x.svelte', source, {
			един: "it's one",
			'{0} броя „{1}“': '“{1}”: {0} `pieces`',
			много: 'many',
			малко: 'few',
			'Общо {0}': 'In total {0}',
			'Има {0} неща': 'There are {0} things',
			тук: 'here'
		});
		expect(out).toBe(`<script lang="ts">
	// Коментар.
	const n = 2;
	const say = n === 1 ? 'it\\'s one' : \`“\${n > 1 ? 'many' : 'few'}”: \${n} \\\`pieces\\\`\`;
	const is = /броя/.test(say);
	const at = new Date(0).toLocaleString('en-GB');
</script>
<!-- Бележка. -->
<p title="In total {n}">  There are {n} things <b>here</b>.</p>{at}{is}`);
	});

	it('stops at a phrase without English', () => {
		expect(() => swap('x.ts', "export const a = 'ново';", {})).toThrow('no English for "ново"');
	});

	it('leaves every file of the site one that compiles', () => {
		const broken: string[] = [];
		for (const file of sources()) {
			const source = read(file);
			if (phrases(file, source).length === 0) continue;
			const out = translate(file, source, dictionary);
			try {
				if (file.endsWith('.svelte')) compile(out, { generate: 'client' });
				else {
					const { diagnostics } = ts.transpileModule(out, { reportDiagnostics: true });
					if (diagnostics?.length) throw new Error(String(diagnostics[0].messageText));
				}
			} catch (e) {
				broken.push(`${file}: ${(e as Error).message}`);
			}
		}
		expect(broken).toEqual([]);
	});
});
