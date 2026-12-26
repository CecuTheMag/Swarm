// Excel workbooks (spec 0045): written with text and whole numbers, a frozen first row and
// column widths; read as the text of each cell.

import { BadZip, unzip, zip } from './zip.ts';
import { escapeXml, xmlParts } from './xml.ts';

export interface Sheet {
	name: string;
	/** The first row is the header. */
	rows: (string | number)[][];
	/** Column widths in characters; others are fitted to the text. */
	widths?: number[];
}

export const XLSX_TYPE = 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet';
const MAIN = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main';
const REL = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n';

/** `A`, `Z`, `AA`: the letters of a column, from 0. */
export function columnName(index: number): string {
	let name = '';
	for (let n = index + 1; n > 0; n = Math.floor((n - 1) / 26)) {
		name = String.fromCharCode(65 + ((n - 1) % 26)) + name;
	}
	return name;
}

/** The column of a cell's address (`C7` → 2), or -1. */
export function columnIndex(address: string): number {
	const letters = /^[A-Z]{1,3}/.exec(address)?.[0] ?? '';
	return [...letters].reduce((n, c) => n * 26 + c.charCodeAt(0) - 64, 0) - 1;
}

/** Sheet names: no `[]:*?/\`, at most 31 characters, none twice. */
function sheetNames(sheets: Sheet[]): string[] {
	const used = new Set<string>();
	return sheets.map(({ name }, i) => {
		const clean = name
			.replace(/[[\]:*?/\\]/g, ' ')
			.trim()
			.replace(/^'+|'+$/g, '')
			.slice(0, 31);
		const unique = clean && !used.has(clean.toLowerCase()) ? clean : `Лист ${i + 1}`;
		used.add(unique.toLowerCase());
		return unique;
	});
}

function sheetXml({ rows, widths }: Sheet): string {
	const columns = Math.max(1, ...rows.map((r) => r.length));
	const cols = Array.from({ length: columns }, (_, c) => {
		const longest = Math.max(
			...rows.slice(0, 500).map((r) =>
				Math.max(
					...String(r[c] ?? '')
						.split('\n')
						.map((line) => line.length)
				)
			)
		);
		const width = widths?.[c] ?? Math.min(60, Math.max(8, longest + 2));
		return `<col min="${c + 1}" max="${c + 1}" width="${width}" customWidth="1"/>`;
	});
	const cells = rows.map((row, r) => {
		const line = row.map((value, c) => {
			const at = `r="${columnName(c)}${r + 1}" s="${r === 0 ? 1 : 0}"`;
			if (value === '') return '';
			if (typeof value === 'number') return `<c ${at}><v>${value}</v></c>`;
			// Text in place, never a formula. Excel holds at most 32,767 characters in a cell.
			const text = escapeXml(value.slice(0, 32_767));
			return `<c ${at} t="inlineStr"><is><t xml:space="preserve">${text}</t></is></c>`;
		});
		return `<row r="${r + 1}">${line.join('')}</row>`;
	});
	return (
		`${HEAD}<worksheet xmlns="${MAIN}"><sheetViews><sheetView workbookViewId="0">` +
		'<pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/>' +
		`</sheetView></sheetViews><cols>${cols.join('')}</cols>` +
		`<sheetData>${cells.join('')}</sheetData></worksheet>`
	);
}

export function writeXlsx(sheets: Sheet[]): Uint8Array<ArrayBuffer> {
	const names = sheetNames(sheets);
	const parts = sheets.map((_, i) => `worksheets/sheet${i + 1}.xml`);
	const type = (part: string, kind: string) =>
		`<Override PartName="/xl/${part}" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.${kind}+xml"/>`;
	const files: Record<string, string> = {
		'[Content_Types].xml':
			`${HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">` +
			'<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>' +
			'<Default Extension="xml" ContentType="application/xml"/>' +
			type('workbook.xml', 'sheet.main') +
			type('styles.xml', 'styles') +
			parts.map((p) => type(p, 'worksheet')).join('') +
			'</Types>',
		'_rels/.rels':
			`${HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">` +
			`<Relationship Id="rId1" Type="${REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>`,
		'xl/workbook.xml':
			`${HEAD}<workbook xmlns="${MAIN}" xmlns:r="${REL}"><sheets>` +
			names
				.map((n, i) => `<sheet name="${escapeXml(n)}" sheetId="${i + 1}" r:id="rId${i + 1}"/>`)
				.join('') +
			'</sheets></workbook>',
		'xl/_rels/workbook.xml.rels':
			`${HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">` +
			parts
				.map((p, i) => `<Relationship Id="rId${i + 1}" Type="${REL}/worksheet" Target="${p}"/>`)
				.join('') +
			`<Relationship Id="rId${parts.length + 1}" Type="${REL}/styles" Target="styles.xml"/></Relationships>`,
		// Two looks: wrapped text, and the bold header.
		'xl/styles.xml':
			`${HEAD}<styleSheet xmlns="${MAIN}"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font>` +
			'<font><b/><sz val="11"/><name val="Calibri"/></font></fonts>' +
			'<fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill>' +
			'<fill><patternFill patternType="solid"><fgColor rgb="FFFFE7B0"/></patternFill></fill></fills>' +
			'<borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="2">' +
			'<xf applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf>' +
			'<xf fontId="1" fillId="2" applyFont="1" applyFill="1" applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf>' +
			'</cellXfs></styleSheet>'
	};
	sheets.forEach((s, i) => (files[`xl/${parts[i]}`] = sheetXml(s)));
	return zip(files);
}

export interface ReadRow {
	/** The row's number in Excel, from 1. */
	line: number;
	fields: string[];
}

export const MAX_FILE = 5_000_000;
const MAX_ROWS = 5_000;
const MAX_COLUMNS = 200;

/** Every string of the shared table, the text of its runs joined; phonetic hints left out. */
function sharedStrings(xml: string): string[] {
	const all: string[] = [];
	let text = '';
	let inText = false;
	let hint = false;
	for (const p of xmlParts(xml)) {
		if ('open' in p) {
			if (p.open === 'si') {
				text = '';
				if (p.empty) all.push('');
			} else if (p.open === 't') inText = !p.empty;
			else if (p.open === 'rPh') hint = !p.empty;
		} else if ('close' in p) {
			if (p.close === 'si') all.push(text);
			else if (p.close === 't') inText = false;
			else if (p.close === 'rPh') hint = false;
		} else if (inText && !hint) text += p.text;
	}
	return all;
}

function sheetRows(xml: string, shared: string[]): ReadRow[] {
	const rows: ReadRow[] = [];
	let row: ReadRow = { line: 0, fields: [] };
	let column = -1;
	let type = '';
	let value = '';
	let reading = false;
	for (const p of xmlParts(xml)) {
		if ('open' in p) {
			if (p.open === 'row') {
				row = { line: Number(p.attrs.r) || row.line + 1, fields: [] };
				column = -1;
			} else if (p.open === 'c') {
				column = p.attrs.r ? columnIndex(p.attrs.r) : column + 1;
				type = p.attrs.t ?? 'n';
				value = '';
			} else if (p.open === 'v' || p.open === 't') reading = !p.empty;
		} else if ('close' in p) {
			if (p.close === 'v' || p.close === 't') reading = false;
			else if (p.close === 'c' && column >= 0 && column < MAX_COLUMNS && value !== '') {
				while (row.fields.length < column) row.fields.push('');
				row.fields[column] = cellText(type, value, shared);
			} else if (p.close === 'row' && row.fields.some((f) => f.trim() !== '')) {
				if (rows.push(row) > MAX_ROWS) throw new BadZip('too many rows');
			}
		} else if (reading) value += p.text;
	}
	return rows;
}

function cellText(type: string, value: string, shared: string[]): string {
	if (type === 's') return shared[Number(value)] ?? '';
	if (type !== 'n') return value;
	// 3.0000000000000004 is how a computed 3 may be stored; Excel shows 15 digits at most.
	const n = Number(value);
	return Number.isFinite(n) ? String(Number(n.toPrecision(15))) : value;
}

/** The sheets of a workbook in its order, blank rows left out. Throws `BadZip`. */
export async function readXlsx(
	bytes: Uint8Array<ArrayBuffer>
): Promise<{ name: string; rows: ReadRow[] }[]> {
	if (bytes.length > MAX_FILE) throw new BadZip('too large');
	const files = await unzip(bytes, (p) =>
		/^\/?xl\/(workbook\.xml|_rels\/workbook\.xml\.rels|sharedStrings\.xml|worksheets\/[^/]+\.xml)$/i.test(
			p
		)
	);
	const book = files.get('xl/workbook.xml');
	if (!book) throw new BadZip('no workbook');
	const targets = new Map<string, string>();
	for (const p of xmlParts(files.get('xl/_rels/workbook.xml.rels') ?? '')) {
		if ('open' in p && p.open === 'Relationship') {
			targets.set(p.attrs.Id, p.attrs.Target.replace(/^\/?(xl\/)?/, 'xl/'));
		}
	}
	const shared = sharedStrings(files.get('xl/sharedStrings.xml') ?? '');
	const sheets: { name: string; rows: ReadRow[] }[] = [];
	for (const p of xmlParts(book)) {
		if (!('open' in p) || p.open !== 'sheet') continue;
		const xml = files.get(targets.get(p.attrs.id) ?? '');
		if (xml !== undefined) sheets.push({ name: p.attrs.name, rows: sheetRows(xml, shared) });
	}
	return sheets;
}
