// New jobs from the app and their results in words (spec 0031): the console's own
// shapes (web/src/lib/protocol), fewer knobs. Tested in jobs.spec.ts.

import { jobError } from '$web/lib/console/job-error';
import type { JobSummary } from '$web/lib/protocol/JobSummary';
import type { PiResult } from '$web/lib/protocol/PiResult';
import type { AiResult } from '$web/lib/protocol/AiResult';
import type { CodeResult } from '$web/lib/protocol/CodeResult';
import type { PytestResult } from '$web/lib/protocol/PytestResult';
import type { NnResult } from '$web/lib/protocol/NnResult';
import type { PtResult } from '$web/lib/protocol/PtResult';
import aiCatalog from '../../../templates/ai/catalog.json';
import codeCatalog from '../../../templates/code/catalog.json';
import { num } from './view';

export type Kind = 'pi' | 'pt' | 'nn' | 'ai' | 'code' | 'pytest';
export type Size = 'small' | 'normal' | 'large';

/** The kinds the app starts itself; the rest open the site's console. */
export const KINDS: { id: Kind; name: string; what: string }[] = [
	{ id: 'pi', name: 'Числото π', what: 'Метод Монте Карло: милиони случайни точки, разделени между устройствата.' },
	{ id: 'pt', name: 'Изображение', what: 'Трасиране на лъчи: всяко устройство рисува част от кадъра.' },
	{ id: 'nn', name: 'Невронна мрежа', what: 'Обучава много малки мрежи с различни настройки и намира най-добрата.' },
	{ id: 'ai', name: 'Въпроси към ИИ', what: 'Езиков модел на устройствата отговаря на въпросите ви, по един на ред.' },
	{ id: 'code', name: 'Код с ИИ', what: 'Модел пише код по задача, други устройства го проверяват със скрити тестове.' },
	{ id: 'pytest', name: 'Тестове на Python', what: 'Пуска тестовете на чужди решения в затворена среда на много устройства.' }
];

export const SITE_KINDS = [
	{ name: 'Разписание', why: 'нужни са данните на училището' },
	{ name: 'Последователности', why: 'нужна е база от последователности' },
	{ name: 'Програма', why: 'нужна е качена програма' }
];

export const aiModels = (aiCatalog as { models: { id: string; name?: string; test?: boolean }[] }).models.filter(
	(m) => !m.test
);
export const codeModels = (codeCatalog as { models: { id: string; name?: string }[] }).models;

const PI = { small: [16, 1 << 22], normal: [64, 1 << 24], large: [256, 1 << 24] } as const;
const PT = {
	small: { width: 640, height: 360, spp: 64, passes: 4 },
	normal: { width: 1280, height: 720, spp: 128, passes: 8 },
	large: { width: 1920, height: 1080, spp: 256, passes: 8 }
} as const;
const NN = {
	small: { hidden: [32, 64], layers: [1], learning_rate: [0.05, 0.1], batch: [32], steps: 300, seeds: 1 },
	normal: { hidden: [32, 64, 128], layers: [1, 2], learning_rate: [0.02, 0.05, 0.1], batch: [32], steps: 600, seeds: 2 },
	large: { hidden: [32, 64, 128, 256], layers: [1, 2], learning_rate: [0.02, 0.05, 0.1, 0.2, 0.4], batch: [16, 32], steps: 600, seeds: 2 }
} as const;

export interface Form {
	kind: Kind;
	size: Size;
	seed: number;
	/** ai: one question per line. */
	prompts: string;
	system: string;
	model: string;
	/** code and pytest: tasks as JSON Lines, as the console takes them. */
	tasks: string;
}

/** The body of `POST /api/networks/{id}/jobs`. `parse` turns task text into tasks. */
export function jobBody(
	f: Form,
	isPublic: boolean,
	parse: { prompts: (t: string) => string[]; code: (t: string) => unknown[]; pytest: (t: string) => unknown[] }
): { template: Kind; params: unknown; quorum?: number } {
	const checked = isPublic ? {} : { quorum: 2 };
	switch (f.kind) {
		case 'pi': {
			const [units, samples] = PI[f.size];
			return { template: 'pi', params: { units, samples_per_unit: samples, seed: f.seed } };
		}
		case 'pt':
			return { template: 'pt', params: { ...PT[f.size], tile: 64, seed: f.seed } };
		case 'nn': {
			const s = NN[f.size];
			return {
				template: 'nn',
				params: {
					dataset: 'mnist',
					steps: s.steps,
					hidden: [...s.hidden],
					layers: [...s.layers],
					learning_rate: [...s.learning_rate],
					batch: [...s.batch],
					seeds: s.seeds,
					seed: f.seed
				}
			};
		}
		case 'ai': {
			const prompts = parse.prompts(f.prompts);
			if (!prompts.length) throw new Error('Напишете поне един въпрос.');
			return {
				template: 'ai',
				params: {
					model: f.model || aiModels[0]?.id,
					prompts,
					...(f.system.trim() ? { system: f.system.trim() } : {}),
					max_new_tokens: 256
				},
				...checked
			};
		}
		case 'code': {
			const tasks = parse.code(f.tasks);
			if (!tasks.length) throw new Error('Добавете поне една задача.');
			return {
				template: 'code',
				params: { model: f.model || codeModels[0]?.id, tasks, rounds: 4 },
				...checked
			};
		}
		case 'pytest': {
			const tasks = parse.pytest(f.tasks);
			if (!tasks.length) throw new Error('Добавете поне една задача.');
			return { template: 'pytest', params: { tasks }, ...checked };
		}
	}
}

export const STATUS: Record<JobSummary['status'], string> = {
	queued: 'чака',
	running: 'изчислява се',
	done: 'готова',
	failed: 'неуспешна'
};

/** A job's result in one line, or null before there is one. */
export function summary(job: JobSummary): string | null {
	const r = job.result as unknown;
	if (!r) return job.error === 'cancelled' ? 'Спряна' : jobError(job);
	switch (job.template) {
		case 'pi': {
			const p = r as PiResult;
			return `π ≈ ${p.pi.toFixed(6).replace('.', ',')} от ${num(p.total)} точки`;
		}
		case 'pt': {
			const p = r as PtResult;
			return `${p.width} × ${p.height} пиксела, ${p.samples_per_pixel} лъча на пиксел`;
		}
		case 'nn': {
			const n = r as NnResult;
			const best = n.rows[0];
			return best
				? `Най-добра: ${best.hidden} неврона × ${best.layers} слоя, точност ${Math.round(best.accuracy * 1000) / 10} %`
				: null;
		}
		case 'ai': {
			const a = r as AiResult;
			return `${a.answers.length} ${a.answers.length === 1 ? 'отговор' : 'отговора'} от ${a.model}`;
		}
		case 'code': {
			const c = r as CodeResult;
			const ok = c.tasks.filter((t) => t.visible_total && t.visible_passed === t.visible_total).length;
			return `${ok} от ${c.tasks.length} решения минават видимите тестове`;
		}
		case 'pytest': {
			const p = r as PytestResult;
			return `${p.solved} от ${p.tasks.length} задачи решени`;
		}
	}
	return null;
}

/** A job's name for its row. */
export function jobName(job: JobSummary): string {
	const k = KINDS.find((k) => k.id === job.template);
	if (job.template === 'program') return (job.params as { name?: string }).name ?? 'Програма';
	if (job.template === 'chat') return 'Разговор с агента';
	return k?.name ?? job.template;
}
