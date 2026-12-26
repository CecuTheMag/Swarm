import { describe, expect, it } from 'vitest';
import type { Ready } from '#lib/protocol/Ready.ts';
import { aboutText, estimateMs, goodText, obstacleText } from './ready.ts';

const ready = (r: Partial<Ready> = {}): Ready => ({
	connected: 4,
	able: 4,
	needed: 2,
	part_ms: 30_000,
	obstacle: null,
	opens_at: null,
	...r
});

describe('how long', () => {
	it('is every copy of every part, shared by the computers that can', () => {
		// 20 parts twice on 4 computers: 10 rounds of half a minute.
		expect(estimateMs(ready(), 20)).toBe(300_000);
		// One part more is a whole round more.
		expect(estimateMs(ready(), 21)).toBe(330_000);
		expect(goodText(ready(), 20)).toBe('Ще отнеме около 5 минути на 4 компютъра.');
	});

	it('is never guessed', () => {
		expect(estimateMs(ready({ part_ms: null }), 20)).toBeNull();
		expect(goodText(ready({ part_ms: null, able: 1, needed: 1 }), 20)).toBe(
			'Може да започне веднага, на 1 компютър. Времето ще се види след първите готови части.'
		);
		expect(estimateMs(ready({ able: 1 }), 20)).toBeNull();
	});

	it('is said as people say it', () => {
		const minute = 60_000;
		expect([10_000, minute, 4.4 * minute, 61 * minute, 100 * minute].map(aboutText)).toEqual([
			'под минута',
			'около минута',
			'около 4 минути',
			'около час',
			'около 1,5 часа'
		]);
	});
});

describe('what stands in the way', () => {
	it('is said with what helps', () => {
		expect(obstacleText(ready())).toBeNull();
		expect(obstacleText(ready({ obstacle: 'too_few', able: 1 }))).toEqual({
			text: 'Нужен е още един компютър: всяка част се проверява, като 2 компютъра я изчислят поотделно.',
			way: 'computers'
		});
		expect(obstacleText(ready({ obstacle: 'none_able', able: 0, connected: 1 }))?.text).toBe(
			'Включеният компютър не може да изчислява такава задача.'
		);
		expect(obstacleText(ready({ obstacle: 'paused' }))?.way).toBe('unpause');
		expect(obstacleText(ready({ obstacle: 'none_connected' }))?.way).toBe('computers');
	});

	it('says when a closed network opens', () => {
		const tonight = new Date();
		tonight.setHours(23, 59, 0, 0);
		const closed = ready({ obstacle: 'closed', opens_at: tonight.getTime() });
		expect(obstacleText(closed)?.text).toContain('Мрежата започва днес в 23:59');
		expect(obstacleText(ready({ obstacle: 'closed' }))?.text).toContain('няма часове');
	});
});
