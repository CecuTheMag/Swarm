// What a job or a team run took, in words (spec 0066).
import type { Effort } from '#lib/protocol/Effort.ts';

/** „под секунда“, „42 с“, „3 мин 5 с“, „2 ч 10 мин“. */
export function spanText(ms: number): string {
	const seconds = Math.round(ms / 1000);
	if (ms < 1000) return 'под секунда';
	if (seconds < 60) return `${seconds} с`;
	const minutes = Math.floor(seconds / 60);
	if (minutes < 60) return seconds % 60 ? `${minutes} мин ${seconds % 60} с` : `${minutes} мин`;
	const rest = Math.round((seconds % 3600) / 60);
	const hours = Math.floor(seconds / 3600) + (rest === 60 ? 1 : 0);
	return rest % 60 ? `${hours} ч ${rest} мин` : `${hours} ч`;
}

/** From the first part given out to the end; while it goes on, to the latest answer. */
export function elapsedMs(e: Effort): number | null {
	const end = e.finished_at ?? e.last_at;
	return e.started_at === null || end === null ? null : Math.max(0, end - e.started_at);
}
