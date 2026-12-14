// The model's answers as HTML: code blocks, inline code, bold, headings and lists. Every
// character is escaped first, so nothing the model writes becomes markup of its own; no
// links, pictures or raw HTML.

const escape = (s: string) =>
	s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

function inline(s: string): string {
	return escape(s)
		.replace(/`([^`\n]+)`/g, '<code>$1</code>')
		.replace(/\*\*([^*\n]+)\*\*/g, '<b>$1</b>');
}

export function markdown(text: string): string {
	const out: string[] = [];
	const lines = text.replace(/\r\n/g, '\n').split('\n');
	let para: string[] = [];
	let list: { tag: 'ul' | 'ol'; items: string[] } | null = null;
	const flush = () => {
		if (para.length) out.push(`<p>${para.map(inline).join('<br>')}</p>`);
		para = [];
		if (list) out.push(`<${list.tag}>${list.items.map((i) => `<li>${inline(i)}</li>`).join('')}</${list.tag}>`);
		list = null;
	};
	for (let i = 0; i < lines.length; i++) {
		const line = lines[i];
		const fence = line.match(/^\s*```\s*([\w+-]*)\s*$/);
		if (fence) {
			flush();
			const code: string[] = [];
			while (++i < lines.length && !/^\s*```\s*$/.test(lines[i])) code.push(lines[i]);
			const lang = fence[1] ? ` data-lang="${escape(fence[1])}"` : '';
			out.push(`<pre${lang}><code>${escape(code.join('\n'))}</code></pre>`);
			continue;
		}
		const heading = line.match(/^(#{1,4})\s+(.*)$/);
		if (heading) {
			flush();
			out.push(`<h4>${inline(heading[2])}</h4>`);
			continue;
		}
		const bullet = line.match(/^\s*[-*]\s+(.*)$/);
		const numbered = line.match(/^\s*\d+[.)]\s+(.*)$/);
		if (bullet || numbered) {
			const tag = bullet ? 'ul' : 'ol';
			if (para.length || (list && list.tag !== tag)) flush();
			list ??= { tag, items: [] };
			list.items.push((bullet ?? numbered)![1]);
			continue;
		}
		if (!line.trim()) {
			flush();
			continue;
		}
		if (list) flush();
		para.push(line);
	}
	flush();
	return out.join('');
}
