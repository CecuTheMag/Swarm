// What the runs of an experiment gave (spec 0063): each part's output is JSON with its row in it.
import { fromBase64 } from '#lib/bytes.ts';
import { writeXlsx } from '#lib/files/xlsx.ts';
import { EXPERIMENTS, heading, type Experiment } from './experiments.ts';

export interface Run {
	/** The row's number in the table, from 1. */
	row: number;
	in: number[];
	out: (number | null)[];
	curve: [number[], number[]];
}

export interface Results {
	experiment: Experiment | null;
	runs: Run[];
	/** Rows that came back without a result. */
	failed: number[];
}

/** Reads the outputs of a job, some of which may not be there yet. */
export function readResults(outputs: (string | null)[]): Results {
	const results: Results = { experiment: null, runs: [], failed: [] };
	outputs.forEach((output, i) => {
		if (output === null) return;
		try {
			const run = JSON.parse(new TextDecoder().decode(fromBase64(output))) as Partial<Run> & {
				experiment?: string;
			};
			const experiment = EXPERIMENTS.find((e) => e.id === run.experiment);
			if (!experiment || !run.in || !run.out || !run.curve) throw new Error('no result');
			results.experiment ??= experiment;
			results.runs.push({ row: i + 1, in: run.in, out: run.out, curve: run.curve });
		} catch {
			results.failed.push(i + 1);
		}
	});
	return results;
}

/** The settings that differ between the runs, by their place; the first if none does. */
export function varying(runs: Run[], experiment: Experiment): number[] {
	const all = experiment.settings.map((_, i) => i);
	const vary = all.filter((i) => runs.some((r) => r.in[i] !== runs[0].in[i]));
	return vary.length > 0 ? vary : [0];
}

/** The results as a workbook: every run, and the course of one. */
export function resultsXlsx(experiment: Experiment, runs: Run[], shown?: Run) {
	const { settings, outputs, curve } = experiment;
	return writeXlsx([
		{
			name: 'Резултати',
			rows: [
				['Ред', ...settings.map(heading), ...outputs.map((o) => o.label)],
				...runs.map((r) => [r.row, ...r.in, ...r.out.map((v) => v ?? '')])
			]
		},
		...(shown
			? [
					{
						name: `Ход на ред ${shown.row}`,
						rows: [[curve.x, curve.y], ...shown.curve[0].map((x, i) => [x, shown.curve[1][i]])]
					}
				]
			: [])
	]);
}
