import { describe, expect, it } from 'vitest';
import {
	countOf,
	mistakeIn,
	putRight,
	rememberedSound,
	rememberSound,
	sameRecording
} from './transcript.ts';

describe('a mistake', () => {
	it('is what one place of a correction changed', () => {
		expect(mistakeIn('президент в Лаплата, снощи', 'президент в Ла Плата, снощи')).toEqual({
			wrong: 'Лаплата',
			right: 'Ла Плата'
		});
		expect(mistakeIn('движението МАО, борба', 'движението Мау, борба')).toBeNull();
		expect(mistakeIn('същото', 'същото')).toBeNull();
		expect(mistakeIn('Добро утро', 'Добро утро, деца')).toBeNull();
		expect(mistakeIn('едно две три четири пет', 'съвсем друго нещо каза човекът')).toBeNull();
	});
	it('is put right as whole words, in any case', () => {
		const text = 'Менделев откри. Законът на менделев, а не Менделевите сънища.';
		expect(countOf(text, 'Менделев')).toBe(2);
		expect(putRight(text, 'Менделев', 'Менделеев')).toBe(
			'Менделеев откри. Законът на Менделеев, а не Менделевите сънища.'
		);
		expect(putRight('Фото синтеза и фото синтеза', 'фото синтеза', 'фотосинтеза')).toBe(
			'Фотосинтеза и фотосинтеза'
		);
	});
	it('may hold any characters', () => {
		expect(putRight('цена 5.50 лв', '5.50', '$1 $& 6')).toBe('цена $1 $& 6 лв');
		expect(countOf('цена 5x50', '5.50')).toBe(0);
	});
});

describe('the sound of a recording', () => {
	// 40 s of a tone with a pause at 22 s.
	const sound = new Float32Array(640_000).map((_, i) =>
		i > 352_000 && i < 360_000 ? 0 : Math.sin(i / 7) / 4
	);
	const chunk = (start_ms: number, ms: number) => ({ sha256: 'a', start_ms, ms });

	it('is known by where it was cut', () => {
		expect(sameRecording(sound, [chunk(0, 22_250), chunk(22_250, 17_750)])).toBe(true);
		expect(sameRecording(sound, [chunk(0, 22_250)])).toBe(false);
		expect(sameRecording(sound, [chunk(0, 20_000), chunk(20_000, 20_000)])).toBe(false);
	});
	it('is remembered for its own transcript only', () => {
		const chunks = [chunk(0, 22_250)];
		rememberSound(chunks, sound);
		expect(rememberedSound(chunks)).toBe(sound);
		expect(rememberedSound([{ ...chunks[0], sha256: 'b' }])).toBeNull();
	});
});
