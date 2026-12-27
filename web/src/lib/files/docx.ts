// Word documents (spec 0045): a title, small print and paragraphs, some with a time in
// front. Nothing else is needed here.

import { escapeXml } from './xml.ts';
import { zip } from './zip.ts';

export const DOCX_TYPE = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document';

export interface Paragraph {
	text: string;
	style?: 'Title' | 'Heading' | 'Note' | 'Code';
	/** Set in grey before the text. */
	lead?: string;
}

const MAIN = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main';
const HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n';

const run = (text: string, look = '') =>
	`<w:r>${look ? `<w:rPr>${look}</w:rPr>` : ''}` +
	text
		.split(/\r?\n/)
		.map((line) => `<w:t xml:space="preserve">${escapeXml(line)}</w:t>`)
		.join('<w:br/>') +
	'</w:r>';

const paragraph = ({ text, style, lead }: Paragraph) =>
	`<w:p>${style ? `<w:pPr><w:pStyle w:val="${style}"/></w:pPr>` : ''}` +
	(lead ? run(`${lead}  `, '<w:color w:val="7A7060"/>') : '') +
	`${run(text)}</w:p>`;

const style = (id: string, name: string, spacing: string, look: string, isDefault = false) =>
	`<w:style w:type="paragraph"${isDefault ? ' w:default="1"' : ''} w:styleId="${id}">` +
	`<w:name w:val="${name}"/>${isDefault ? '' : '<w:basedOn w:val="Normal"/>'}` +
	`<w:pPr><w:spacing ${spacing}/></w:pPr><w:rPr>${look}</w:rPr></w:style>`;

export function writeDocx(paragraphs: Paragraph[]): Uint8Array<ArrayBuffer> {
	return zip({
		'[Content_Types].xml':
			`${HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">` +
			'<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>' +
			'<Default Extension="xml" ContentType="application/xml"/>' +
			'<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>' +
			'<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>',
		'_rels/.rels':
			`${HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">` +
			'<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>',
		'word/_rels/document.xml.rels':
			`${HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">` +
			'<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>',
		'word/styles.xml':
			`${HEAD}<w:styles xmlns:w="${MAIN}">` +
			style(
				'Normal',
				'Normal',
				'w:after="120" w:line="276" w:lineRule="auto"',
				'<w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:lang w:val="bg-BG"/>',
				true
			) +
			style('Title', 'Title', 'w:after="80"', '<w:b/><w:sz w:val="36"/>') +
			style('Note', 'Note', 'w:after="240"', '<w:color w:val="7A7060"/><w:sz w:val="19"/>') +
			style('Heading', 'Heading', 'w:before="240" w:after="80"', '<w:b/><w:sz w:val="26"/>') +
			style(
				'Code',
				'Code',
				'w:after="120"',
				'<w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:sz w:val="18"/>'
			) +
			'</w:styles>',
		// A4, margins of 2 cm.
		'word/document.xml':
			`${HEAD}<w:document xmlns:w="${MAIN}"><w:body>${paragraphs.map(paragraph).join('')}` +
			'<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134" w:header="567" w:footer="567" w:gutter="0"/></w:sectPr>' +
			'</w:body></w:document>'
	});
}
