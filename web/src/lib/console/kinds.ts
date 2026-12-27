// Each job kind's name and icon in the console, in one place.
import type { JobSummary } from '#lib/protocol/JobSummary.ts';

/** The name of the ready experiments' program in a network (spec 0063). */
export const PROGRAM_NAME = 'Swarm experiments';

const names: Record<string, string> = {
	pt: 'Изображение',
	nn: 'Невронна мрежа',
	pi: 'Числото π',
	tt: 'Разписание',
	sw: 'Последователности',
	ai: 'Текст с ИИ',
	pytest: 'Тестове на Python',
	code: 'Код с ИИ',
	chat: 'Разговор с модел',
	img: 'Картини с ИИ',
	asr: 'Реч в текст',
	program: 'Програма'
};

const icons = {
	pt: 'image',
	nn: 'network',
	pi: 'atom',
	program: 'code',
	tt: 'school',
	sw: 'dna',
	ai: 'chip',
	pytest: 'check',
	code: 'code',
	chat: 'chip',
	img: 'image',
	asr: 'mic'
} as const;

/** The job's kind as people call it; a program job, its program's name. */
export function kindName(job: Pick<JobSummary, 'template' | 'params'>): string {
	if (job.template === 'program') {
		const name = (job.params as { name?: unknown } | null)?.name;
		if (name === PROGRAM_NAME) return 'Опит с много настройки';
		if (typeof name === 'string' && name) return name;
	}
	if (isTexts(job)) return names.ai;
	return names[job.template] ?? job.template;
}

/** Many texts for the larger model (spec 0067): shown as the browser model's answers are. */
export const isTexts = (job: Pick<JobSummary, 'template' | 'params'>) =>
	job.template === 'chat' && Array.isArray((job.params as { prompts?: unknown } | null)?.prompts);

/** A run of the ready experiments (spec 0063), which are one program. */
export const isExperiment = (job: Pick<JobSummary, 'template' | 'params'>) =>
	job.template === 'program' && (job.params as { name?: unknown } | null)?.name === PROGRAM_NAME;

/** The icon of the job's kind. */
export function kindIcon(template: string) {
	return icons[template as keyof typeof icons] ?? 'atom';
}
