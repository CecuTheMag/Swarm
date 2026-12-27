// Many texts, one thing to do with each (spec 0043): what people ask for, as prompts for a
// language model.

export interface TextTask {
	id: string;
	name: string;
	/** Told to the model before every text. */
	system: string;
	/** The longest piece given at once, in characters: an answer as long as the text must
	 * fit what the model may write (512 tokens). */
	piece: number;
	tokens: number;
}

export const TEXT_TASKS: TextTask[] = [
	{
		id: 'summary',
		name: 'Обобщи накратко',
		system:
			'Обобщи текста на български в две-три изречения. Пиши само обобщението, без факти, които не са в текста.',
		piece: 3500,
		tokens: 256
	},
	{
		id: 'translate',
		name: 'Преведи на български',
		system: 'Преведи текста на български. Пиши само превода.',
		piece: 800,
		tokens: 512
	},
	{
		id: 'correct',
		name: 'Поправи грешките',
		system:
			'Поправи правописните и пунктуационните грешки в текста, без да променяш смисъла. Пиши само поправения текст.',
		piece: 800,
		tokens: 512
	},
	{
		id: 'own',
		name: 'Друго…',
		system: '',
		piece: 1500,
		tokens: 512
	}
];

/** The texts in what was pasted: an empty line stands between two of them. */
export const splitTexts = (pasted: string): string[] =>
	pasted
		.split(/\n\s*\n/)
		.map((t) => t.trim())
		.filter(Boolean);

/** A text in pieces of at most `most` characters, cut after a sentence where there is
 * one, else between words. */
export function pieces(text: string, most: number): string[] {
	const out: string[] = [];
	let rest = text.trim();
	while (rest.length > most) {
		const head = rest.slice(0, most);
		const sentence = Math.max(...['. ', '! ', '? ', '\n'].map((end) => head.lastIndexOf(end)));
		const word = head.lastIndexOf(' ');
		// Not a sliver: a sentence that ends too early gives way to a word.
		const at = sentence > most / 3 ? sentence + 1 : word > 0 ? word : most;
		out.push(rest.slice(0, at).trim());
		rest = rest.slice(at).trim();
	}
	if (rest) out.push(rest);
	return out;
}

export const EXAMPLE_TEXTS = `Училищната библиотека вече работи и в събота от 9 до 13 часа. Учениците могат да вземат до три книги за две седмици. За учебниците срокът е до края на годината, а изгубена книга се възстановява със същата или с подобна.

На 12 март осмите класове ще посетят Националния природонаучен музей. Тръгваме в 8:30 от главния вход. Носете вода, закуска и тетрадка. Връщаме се около 14 часа, а следобедните часове отпадат.`;

/** Texts another page hands to the page for texts, once: a transcript to be summarised. */
let carried: string[] = [];
export function carryTexts(texts: string[]) {
	carried = texts;
}
export function takeTexts(): string[] {
	const texts = carried;
	carried = [];
	return texts;
}
