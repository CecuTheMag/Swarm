// A finished team run as a Word document (spec 0066), for whoever was not there.
import { modelName } from '#lib/model-name.ts';
import { OUTCOME_TEXT } from '#lib/console/pytest.ts';
import { elapsedMs, spanText } from '#lib/console/took.ts';
import type { Paragraph } from '#lib/files/docx.ts';
import type { Effort } from '#lib/protocol/Effort.ts';
import type { TeamRun } from '#lib/protocol/TeamRun.ts';

export function teamReport(run: TeamRun, effort: Effort | null, network: string): Paragraph[] {
	const result = run.result;
	if (!result) return [];
	const out: Paragraph[] = [
		{ text: 'Модул, написан от екип компютри', style: 'Title' },
		{
			text: `Мрежа „${network}“ · ${new Date(run.created_at).toLocaleString('bg-BG')} · модел ${modelName(run.model)}`,
			style: 'Note'
		},
		{ text: 'Цел', style: 'Heading' },
		{ text: run.goal },
		{ text: 'Резултат', style: 'Heading' },
		{
			text: result.solved
				? `Модулът минава всички ${result.total} теста.`
				: `Модулът минава ${result.passed} от ${result.total} теста и не е готов за използване.`
		}
	];
	if (result.repaired)
		out.push({ text: 'След първото сглобяване имаше грешка и моделът я поправи.' });
	for (const f of result.failures)
		out.push({
			lead: OUTCOME_TEXT[f.outcome] ?? f.outcome,
			text: f.message ? `${f.name}\n${f.message}` : f.name
		});
	out.push({ text: 'Кой какво направи', style: 'Heading' });
	for (const p of result.parts)
		out.push({
			lead: p.name,
			text:
				`написа ${p.written_by || '—'}, провериха ${p.checked_by.join(', ') || '—'}; ` +
				`минават ${p.passed} от ${p.total} проверки${p.rewritten ? '; писана два пъти' : ''}`
		});
	const elapsed = effort && elapsedMs(effort);
	if (effort && elapsed !== null) {
		out.push(
			{ text: 'Какво отне', style: 'Heading' },
			{
				text:
					`${spanText(elapsed)} от началото до края; ${spanText(effort.work_ms)} работа ` +
					`на всички компютри (${effort.computers}).`
			}
		);
	}
	out.push(
		{ text: 'solution.py', style: 'Heading' },
		{ text: result.module, style: 'Code' },
		{
			text: 'Кодът е написан от езиков модел. Тестовете проверяват само това, което пише в тях: прочетете го, преди да го използвате.',
			style: 'Note'
		}
	);
	return out;
}
