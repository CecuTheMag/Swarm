// Why a job failed, in a sentence for people (spec 0038). The coordinator's own words are
// in English, for its log and the API.
import type { JobSummary } from '#lib/protocol/JobSummary.ts';

const lost: Record<string, string> = {
	disconnected: 'устройствата губеха връзка, преди да върнат резултат',
	failed: 'никое устройство не успя да изчисли една от частите',
	invalid: 'устройствата връщаха резултат, който не мина проверката',
	expired: 'устройствата не отговориха навреме'
};

/** The reason in Bulgarian with what to do about it, or null: it did not fail, or it was
 * stopped on purpose. */
export function jobError(job: Pick<JobSummary, 'error'>): string | null {
	const { error } = job;
	if (!error || error === 'cancelled') return null;
	const last = /^unit \d+ was given out \d+ times without a result \(last: (\w+)\)$/.exec(error);
	if (last && lost[last[1]]) {
		return `Не завърши: ${lost[last[1]]}. Проверете кои устройства са на линия и я пуснете отново.`;
	}
	if (/^results for unit \d+ never agreed/.test(error)) {
		return 'Не завърши: устройствата получиха различни отговори за една и съща част, затова не приехме нито един. Пуснете я отново.';
	}
	if (error.startsWith('aggregation failed:')) {
		return 'Всички части са изчислени, но сървърът не успя да ги събере в един резултат. Кажете на този, който поддържа сървъра.';
	}
	return `Не завърши: ${error}`;
}
