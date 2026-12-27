// One agent made of many computers (spec 0035): words for a team run's states and phases.
import type { TeamRun } from '#lib/protocol/TeamRun.ts';
import type { TeamStatus } from '#lib/protocol/TeamStatus.ts';

export const TEAM_STATUS_TEXT: Record<TeamStatus, string> = {
	planning: 'планира',
	writing: 'пише',
	testing: 'тества',
	repairing: 'поправя',
	done: 'готов',
	failed: 'неуспешен'
};

export const TEAM_PHASE_TEXT: Record<string, string> = {
	plan: 'План',
	write: 'Писане',
	check: 'Проверка',
	test: 'Тест на целия модул',
	repair: 'Поправка'
};

export const teamFinished = (r: TeamRun) => r.status === 'done' || r.status === 'failed';

/** The run's error in words: a stopped run is not a failure of the computers. */
export function teamErrorText(error: string | undefined): string | null {
	if (!error) return null;
	if (error === 'cancelled') return 'Спряна от собственика на мрежата.';
	return error;
}

/** The median time of the last finished runs, or null: the page never guesses. */
export function usualMs(runs: TeamRun[]): number | null {
	const times = runs
		.filter((r) => r.status === 'done' && r.finished_at !== null)
		.slice(0, 5)
		.map((r) => r.finished_at! - r.created_at)
		.sort((a, b) => a - b);
	return times.length ? times[Math.floor(times.length / 2)] : null;
}
