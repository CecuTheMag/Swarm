// Whether a job can run and how long it will take, in words (spec 0043).
import type { Ready } from '#lib/protocol/Ready.ts';

const computers = (n: number) => (n === 1 ? '1 компютър' : `${n} компютъра`);

/** The time `parts` parts take on the computers that can, or null when no part of the kind
 * was computed yet: the page never guesses. */
export function estimateMs(ready: Ready, parts: number): number | null {
	if (ready.part_ms === null || ready.able < ready.needed || parts < 1) return null;
	return Math.ceil((parts * ready.needed) / ready.able) * ready.part_ms;
}

/** „под минута“, „около 4 минути“, „около 2 часа“. */
export function aboutText(ms: number): string {
	const minutes = Math.round(ms / 60_000);
	if (ms < 45_000) return 'под минута';
	if (minutes <= 1) return 'около минута';
	if (minutes < 60) return `около ${minutes} минути`;
	const hours = Math.round(minutes / 30) / 2;
	return hours === 1 ? 'около час' : `около ${String(hours).replace('.', ',')} часа`;
}

/** What to say of a job of `parts` parts that could start now. */
export function goodText(ready: Ready, parts: number): string {
	const ms = estimateMs(ready, parts);
	const on = `на ${computers(ready.able)}`;
	return ms === null
		? `Може да започне веднага, ${on}. Времето ще се види след първите готови части.`
		: `Ще отнеме ${aboutText(ms)} ${on}.`;
}

export type Way = 'computers' | 'which' | 'unpause' | 'hours';

/** What stands in the way, and what helps. */
export function obstacleText(ready: Ready): { text: string; way: Way } | null {
	switch (ready.obstacle) {
		case null:
			return null;
		case 'paused':
			return { text: 'Мрежата е на пауза: компютрите ѝ не изчисляват.', way: 'unpause' };
		case 'closed':
			return {
				text: ready.opens_at
					? `Сега е извън часовете за работа. Мрежата започва ${opensText(ready.opens_at)}.`
					: 'Мрежата няма часове, в които да работи.',
				way: 'hours'
			};
		case 'none_connected':
			return { text: 'Няма включен компютър, който да изчислява.', way: 'computers' };
		case 'none_able':
			return {
				text:
					ready.connected === 1
						? 'Включеният компютър не може да изчислява такава задача.'
						: `Нито един от включените ${ready.connected} компютъра не може да изчислява такава задача.`,
				way: 'which'
			};
		case 'too_few': {
			const more = ready.needed - ready.able;
			return {
				text: `${more === 1 ? 'Нужен е още един компютър' : `Нужни са още ${more} компютъра`}: всяка част се проверява, като ${ready.needed} компютъра я изчислят поотделно.`,
				way: 'computers'
			};
		}
	}
}

function opensText(ms: number, now = new Date()): string {
	const at = new Date(ms);
	const time = at.toLocaleTimeString('bg-BG', { hour: '2-digit', minute: '2-digit' });
	if (at.toDateString() === now.toDateString()) return `днес в ${time}`;
	const day = at.toLocaleDateString('bg-BG', { weekday: 'long', day: 'numeric', month: 'long' });
	return `на ${day}, в ${time}`;
}
