// The little XML that office files need (spec 0045).

/** Text for an element or an attribute. XML has no way to hold most control characters. */
export const escapeXml = (text: string) =>
	text
		// eslint-disable-next-line no-control-regex -- exactly the characters XML 1.0 forbids
		.replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\ufffe\uffff]/g, '')
		.replace(/[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/g, '\ufffd')
		.replaceAll('&', '&amp;')
		.replaceAll('<', '&lt;')
		.replaceAll('>', '&gt;')
		.replaceAll('"', '&quot;');

const NAMED: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'" };

export const unescapeXml = (text: string) =>
	text.replace(/&(?:#x([0-9a-f]{1,6})|#(\d{1,7})|(\w+));/gi, (whole, hex, dec, name) => {
		if (name) return NAMED[name] ?? whole;
		const code = hex ? parseInt(hex, 16) : Number(dec);
		return code <= 0x10ffff ? String.fromCodePoint(code) : whole;
	});

export type XmlPart =
	| { open: string; attrs: Record<string, string>; empty: boolean }
	| { close: string }
	| { text: string };

const PART =
	/<!--[\s\S]*?-->|<!\[CDATA\[([\s\S]*?)\]\]>|<[?!][^>]*>|<\/([^\s>]+)\s*>|<([^\s/>]+)((?:[^>"']|"[^"]*"|'[^']*')*)>|([^<]+)/g;

const local = (name: string) => name.slice(name.indexOf(':') + 1);

/** The parts of a document in order. Names are without their prefix
 * (`x:row` is `row`, `r:id` is `id`). */
export function* xmlParts(xml: string): Generator<XmlPart> {
	for (const [, cdata, close, open, rest, text] of xml.matchAll(PART)) {
		if (cdata !== undefined) yield { text: cdata };
		else if (close) yield { close: local(close) };
		else if (text) yield { text: unescapeXml(text) };
		else if (open) {
			const attrs: Record<string, string> = {};
			for (const [, k, a, b] of rest.matchAll(/([^\s=]+)\s*=\s*(?:"([^"]*)"|'([^']*)')/g)) {
				attrs[local(k)] = unescapeXml(a ?? b);
			}
			yield { open: local(open), attrs, empty: rest.trimEnd().endsWith('/') };
		}
	}
}
