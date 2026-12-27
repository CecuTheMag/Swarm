// A ready search among proteins (spec 0064): the prepared sets, the questions, and what a
// person's own letters must be.
import animals from './animals.json';
import { ENGLISH } from '#lib/ui/language.ts';

export type SetId = 'animals' | 'human';

export interface Question {
	id: string;
	name: string;
	text: string;
	set: SetId;
	/** The protein asked about, by its number in the animals' set. */
	protein: string;
	/** One letter changed: its place, from 1, and the new letter. */
	change?: [number, string];
	/** What the results call it. */
	label: string;
	/** Results kept. */
	top: number;
}

export const QUESTIONS: Question[] = [
	{
		id: 'blood',
		name: 'Кръвна проба',
		text: 'Белтък от кръвта на болен човек. Кой е и коя буква в него е различна?',
		set: 'human',
		protein: 'P68871',
		// Glutamic acid to valine: sickle-cell anaemia. Counted with the first methionine.
		change: [7, 'V'],
		label: 'Белтък от кръвната проба',
		top: 10
	},
	{
		id: 'whale',
		name: 'Роднините на кашалота',
		text: 'Белтъкът, с който мускулите на кашалота пазят кислород. На кое животно прилича най-много?',
		set: 'animals',
		protein: 'P02185',
		label: 'Миоглобин на кашалот',
		top: 45
	},
	{
		id: 'human',
		name: 'Човекът сред животните',
		text: 'Хемоглобинът на човека до този на маймуни, коне, птици и риби.',
		set: 'animals',
		protein: 'P68871',
		label: 'Хемоглобин на човек',
		top: 50
	},
	{
		id: 'insulin',
		name: 'Инсулин за хората',
		text: 'Преди хората с диабет получаваха инсулин от животни. Чий е най-близо до нашия?',
		set: 'animals',
		protein: 'P01308',
		label: 'Инсулин на човек',
		top: 35
	}
];

/** The sets' sizes, as the page says them (scripts/protein-sets.py). */
export const SETS: Record<SetId, { name: string; proteins: number; letters: number }> = {
	animals: { name: 'Белтъци на животни', proteins: 231, letters: 30_833 },
	human: { name: 'Всички човешки белтъци', proteins: 20_429, letters: 11_417_710 }
};

/** A set's FASTA text, from its compressed bytes; a server may have had it unpacked already. */
export async function unpack(bytes: Uint8Array<ArrayBuffer>): Promise<string> {
	if (bytes[0] !== 0x1f || bytes[1] !== 0x8b) return new TextDecoder().decode(bytes);
	const plain = new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'));
	return new Response(plain).text();
}

export async function loadSet(id: SetId): Promise<string> {
	const response = await fetch(`/proteins/${id}.fasta.gz`);
	if (!response.ok) throw new Error('Белтъците не се заредиха. Опитайте пак.');
	return unpack(new Uint8Array(await response.arrayBuffer()));
}

/** A question's letters, out of the animals' set. */
export function letters(q: Question, fasta: string): string {
	const at = fasta.indexOf(`>${q.protein} `);
	if (at < 0) throw new Error(`no protein ${q.protein}`);
	const start = fasta.indexOf('\n', at) + 1;
	const found = fasta.slice(start, fasta.indexOf('\n', start));
	if (!q.change) return found;
	const [place, letter] = q.change;
	return found.slice(0, place - 1) + letter + found.slice(place);
}

export const MAX_LETTERS = 10_000;

/** The letters of a protein as a person pastes them, with or without a FASTA line and
 *  numbers; or what is wrong with them. */
export function ownLetters(text: string): { letters: string } | { problem: string } {
	const lines = text.trim().split(/\r?\n/);
	if (lines.filter((l) => l.startsWith('>')).length > 1) {
		return { problem: 'Поставете само един белтък.' };
	}
	const found = lines
		.filter((l) => !l.startsWith('>'))
		.join('')
		.replace(/[\s\d]/g, '')
		.replace(/\*$/, '')
		.toUpperCase();
	if (found === '') return { problem: 'Поставете буквите на белтъка.' };
	const strange = /[^A-Z]/u.exec(found);
	if (strange) return { problem: `„${strange[0]}“ не е буква на аминокиселина.` };
	if (found.length < 10) return { problem: 'Твърде кратко е: нужни са поне 10 букви.' };
	if (found.length > MAX_LETTERS) {
		return { problem: `Най-много ${MAX_LETTERS} букви, а са ${found.length}.` };
	}
	if (/^[ACGTUN]+$/.test(found)) {
		return { problem: 'Това прилича на ДНК. Тук се търсят белтъци, в които има и други букви.' };
	}
	return { letters: found };
}

const NAMES = animals as unknown as Record<string, [string, string]>;

/** A protein's name in a prepared set taken apart, with the animal in the site's language;
 *  null for a name from anywhere else. */
export function known(
	name: string,
	english = ENGLISH
): { protein: string; animal: string; latin: string } | null {
	const parts = /^(\w+) (.+), ([^,]+)$/.exec(name);
	const animal = parts && Object.hasOwn(NAMES, parts[3]) ? NAMES[parts[3]] : undefined;
	if (!parts || !animal) return null;
	return { protein: parts[2], animal: animal[english ? 1 : 0], latin: parts[3] };
}
