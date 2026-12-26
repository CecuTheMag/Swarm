import { deflateRawSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { writeDocx } from './docx.ts';
import { columnIndex, columnName, readXlsx, writeXlsx } from './xlsx.ts';
import { escapeXml, unescapeXml, xmlParts } from './xml.ts';
import { BadZip, crc32, unzip, zip } from './zip.ts';

const bytes = (text: string) => new TextEncoder().encode(text);

/** An archive whose one file is compressed, as Excel writes them. */
function deflated(path: string, content: Uint8Array): Uint8Array<ArrayBuffer> {
	const name = bytes(path);
	const data = deflateRawSync(content);
	const out = new DataView(new ArrayBuffer(30 + name.length + data.length + 46 + name.length + 22));
	const all = new Uint8Array(out.buffer);
	const directory = 30 + name.length + data.length;
	for (const [at, sign, head] of [
		[0, 0x04034b50, 4],
		[directory, 0x02014b50, 6]
	]) {
		out.setUint32(at, sign, true);
		out.setUint16(at + head + 4, 8, true);
		out.setUint32(at + head + 10, crc32(content), true);
		out.setUint32(at + head + 14, data.length, true);
		out.setUint32(at + head + 18, content.length, true);
		out.setUint16(at + head + 22, name.length, true);
	}
	all.set(name, 30);
	all.set(data, 30 + name.length);
	all.set(name, directory + 46);
	const end = directory + 46 + name.length;
	out.setUint32(end, 0x06054b50, true);
	out.setUint16(end + 10, 1, true);
	out.setUint32(end + 16, directory, true);
	return all;
}

describe('zip', () => {
	it('reads back what it writes, and only what is wanted', async () => {
		const made = zip({ 'a.txt': 'здравей', 'б/в.xml': '<x/>' });
		expect(await unzip(made, () => true)).toEqual(
			new Map([
				['a.txt', 'здравей'],
				['б/в.xml', '<x/>']
			])
		);
		expect([...(await unzip(made, (p) => p === 'a.txt')).keys()]).toEqual(['a.txt']);
		expect(crc32(bytes('123456789'))).toBe(0xcbf43926);
	});

	it('unpacks compressed files, and stops at the limit whatever the header says', async () => {
		const text = 'Рояк '.repeat(1000);
		const made = deflated('x', bytes(text));
		expect((await unzip(made, () => true)).get('x')).toBe(text);
		// 50 MB of zeros pack into 50 KB; the header is made to claim 10 bytes.
		const bomb = deflated('x', new Uint8Array(50_000_000));
		expect(bomb.length).toBeLessThan(100_000);
		new DataView(bomb.buffer).setUint32(bomb.length - 22 - 1 - 46 + 24, 10, true);
		await expect(unzip(bomb, () => true)).rejects.toThrow('too large');
	});

	it('refuses what is no archive or is cut anywhere', async () => {
		const made = deflated('x', bytes('Рояк '.repeat(50)));
		for (const bad of [new Uint8Array(0), bytes('Клас;Предмет'), new Uint8Array(100_000)]) {
			await expect(unzip(bad, () => true)).rejects.toThrow(BadZip);
		}
		for (let n = 0; n < made.length; n += 7) {
			await expect(unzip(made.slice(0, n), () => true)).rejects.toThrow(BadZip);
		}
	});
});

describe('xml', () => {
	it('keeps any text, without what XML forbids', () => {
		const text = `„А“ < Б & "В" > 'Г' \u{1f41d}`;
		expect(unescapeXml(escapeXml(text))).toBe(text);
		expect(escapeXml('a\u0000b\u000bc\ud800d')).toBe('abc\ufffdd');
		expect(unescapeXml('&#1041;&#x411;&none;')).toBe('ББ&none;');
	});

	it('reads names without prefixes, attributes, comments and CDATA', () => {
		const xml = `<?xml version="1.0"?><!-- <no/> --><x:a r:id="1>2" b='&amp;'><b/><![CDATA[<c>]]>т</x:a>`;
		expect([...xmlParts(xml)]).toEqual([
			{ open: 'a', attrs: { id: '1>2', b: '&' }, empty: false },
			{ open: 'b', attrs: {}, empty: true },
			{ text: '<c>' },
			{ text: 'т' },
			{ close: 'a' }
		]);
	});
});

describe('Excel workbooks', () => {
	it('names columns as Excel does', () => {
		expect([0, 25, 26, 701, 702].map(columnName)).toEqual(['A', 'Z', 'AA', 'ZZ', 'AAA']);
		expect(['A1', 'Z9', 'AA10', 'ZZ1', 'AAA1', '7'].map(columnIndex)).toEqual([
			0, 25, 26, 701, 702, -1
		]);
	});

	it('reads back what it writes: text, numbers, line breaks, empty cells', async () => {
		const rows = [
			['Име', 'Брой', 'Бележка'],
			['=1+1', 4, 'ред\nдруг & <трети>'],
			['', '', ' с интервали ']
		];
		const sheets = await readXlsx(
			writeXlsx([
				{ name: '8А/8Б: [план]', rows },
				{ name: '8А/8Б: [план]', rows: [['x']] }
			])
		);
		expect(sheets.map((s) => s.name)).toEqual(['8А 8Б   план', 'Лист 2']);
		expect(sheets[0].rows).toEqual([
			{ line: 1, fields: ['Име', 'Брой', 'Бележка'] },
			{ line: 2, fields: ['=1+1', '4', 'ред\nдруг & <трети>'] },
			{ line: 3, fields: ['', '', ' с интервали '] }
		]);
	});

	it('never writes a formula', async () => {
		const files = await unzip(
			writeXlsx([{ name: 'A', rows: [['a'], ['=HYPERLINK("x")']] }]),
			() => true
		);
		expect(files.get('xl/worksheets/sheet1.xml')).not.toContain('<f');
	});

	it('reads what Excel writes: shared and rich strings, computed cells, gaps', async () => {
		const main = 'xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"';
		const book = zip({
			'xl/workbook.xml': `<workbook ${main} xmlns:r="r"><sheets><sheet name="План" sheetId="3" r:id="rId7"/></sheets></workbook>`,
			'xl/_rels/workbook.xml.rels':
				'<Relationships><Relationship Id="rId7" Type="t" Target="/xl/worksheets/sheet3.xml"/></Relationships>',
			'xl/sharedStrings.xml': `<sst ${main}><si><t>Клас</t></si><si><r><t>8</t></r><r><rPr><b/></rPr><t>А</t></r><rPh sb="0" eb="1"><t>не</t></rPh></si></sst>`,
			'xl/worksheets/sheet3.xml': `<worksheet ${main}><sheetData>
				<row r="2"><c r="A2" t="s"><v>0</v></c><c r="D2" t="str"><f>"а"&amp;"б"</f><v>аб</v></c></row>
				<row r="3"><c r="A3" s="2"/></row>
				<row r="5"><c r="A5" t="s"><v>1</v></c><c r="B5"><v>3.0000000000000004</v></c></row>
				</sheetData></worksheet>`
		});
		expect(await readXlsx(book)).toEqual([
			{
				name: 'План',
				rows: [
					{ line: 2, fields: ['Клас', '', '', 'аб'] },
					{ line: 5, fields: ['8А', '3'] }
				]
			}
		]);
	});

	it('refuses a Word file and too many rows', async () => {
		await expect(readXlsx(writeDocx([{ text: 'x' }]))).rejects.toThrow(BadZip);
		const rows = Array.from({ length: 5_001 }, () => ['x']);
		await expect(readXlsx(writeXlsx([{ name: 'A', rows }]))).rejects.toThrow(BadZip);
	});
});

describe('Word documents', () => {
	it('hold the paragraphs in order, with their times', async () => {
		const files = await unzip(
			writeDocx([
				{ text: 'Урок', style: 'Title' },
				{ text: 'първи ред\nвтори <ред>', lead: '0:30' }
			]),
			() => true
		);
		const parts = [...xmlParts(files.get('word/document.xml')!)];
		expect(parts.flatMap((p) => ('text' in p && p.text.trim() ? [p.text] : []))).toEqual([
			'Урок',
			'0:30  ',
			'първи ред',
			'втори <ред>'
		]);
		expect(files.get('word/document.xml')).toContain('<w:pStyle w:val="Title"/>');
	});
});
