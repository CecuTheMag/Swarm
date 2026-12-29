// Language-model jobs in the console (spec 0017): prompts from a file or the form, and
// the answers saved as a table.
import { writeXlsx } from '#lib/files/xlsx.ts';
import { asText } from '#lib/school/csv.ts';

/**
 * Prompts from text: JSON Lines (each line a string, or an object with a `prompt`), or
 * else one prompt per line. Empty lines are skipped.
 */
export function parsePrompts(text: string): string[] {
	const lines = text
		.split(/\r?\n/)
		.map((l) => l.trim())
		.filter((l) => l !== '');
	const looksJson = lines.length > 0 && lines.every((l) => l.startsWith('{') || l.startsWith('"'));
	if (!looksJson) return lines;
	return lines.map((line, i) => {
		let value: unknown;
		try {
			value = JSON.parse(line);
		} catch {
			throw new Error(
				`Ред ${i + 1} не се чете: липсва скоба или кавичка. Поправете го или напишете по един въпрос на ред, без скоби.`
			);
		}
		if (typeof value === 'string') return value;
		const prompt = (value as { prompt?: unknown } | null)?.prompt;
		if (typeof prompt !== 'string') {
			throw new Error(
				`Ред ${i + 1} няма поле "prompt" с текст. Добавете го или напишете по един въпрос на ред, без скоби.`
			);
		}
		return prompt;
	});
}

const cell = (v: string) => (/[",\r\n]/.test(v) ? `"${v.replaceAll('"', '""')}"` : v);

/**
 * The answers as CSV, in prompt order: number, prompt, answer. A byte-order mark first,
 * so spreadsheet programs read the Cyrillic correctly.
 */
export function answersCsv(prompts: string[], answers: (string | null)[]): string {
	const rows = answerRows(prompts, answers).map((r) => r.map(String));
	return '﻿' + rows.map((r) => r.map((v) => cell(asText(v))).join(',')).join('\r\n') + '\r\n';
}

const answerRows = (prompts: string[], answers: (string | null)[]): (string | number)[][] => [
	['№', 'Въпрос', 'Отговор'],
	...prompts.map((p, i) => [i + 1, p, answers[i] ?? ''])
];

/** The answers as an Excel workbook (spec 0045). */
export const answersXlsx = (prompts: string[], answers: (string | null)[]) =>
	writeXlsx([{ name: 'Отговори', widths: [6, 50, 80], rows: answerRows(prompts, answers) }]);

/** The answers as plain text: each prompt, then its answer, then a blank line. */
export function answersText(prompts: string[], answers: (string | null)[]): string {
	return prompts.map((p, i) => `${i + 1}. ${p}\n${answers[i] ?? '—'}\n`).join('\n');
}
