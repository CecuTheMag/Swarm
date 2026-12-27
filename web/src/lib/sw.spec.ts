import { describe, expect, it } from 'vitest';
import { alignmentBlocks, alignmentText, parseQueries } from './sw.ts';

describe('sequence alignment helpers', () => {
	it('reads queries from FASTA, or one query without a header', () => {
		expect(parseQueries('>first gene\nACGT\nACGT\n\n>second\r\nTT GG\n')).toEqual([
			{ name: 'first gene', sequence: 'ACGTACGT' },
			{ name: 'second', sequence: 'TTGG' }
		]);
		expect(parseQueries('MKVLA\nWW')).toEqual([{ name: 'заявка', sequence: 'MKVLAWW' }]);
		expect(parseQueries('>empty\n>x\nA')).toEqual([{ name: 'x', sequence: 'A' }]);
	});

	it('numbers the rows of each block as in the sequences', () => {
		const blocks = alignmentBlocks(
			{
				query_row: 'ACGT-ACGTA',
				middle: '|||| |||||',
				target_row: 'ACGTTACGTA',
				query_start: 5,
				target_start: 100
			},
			4
		);
		expect(blocks.map((b) => [b.queryStart, b.query, b.queryEnd])).toEqual([
			[5, 'ACGT', 8],
			[9, '-ACG', 11],
			[12, 'TA', 13]
		]);
		expect(blocks.map((b) => [b.targetStart, b.targetEnd])).toEqual([
			[100, 103],
			[104, 107],
			[108, 109]
		]);
	});

	it('puts every mark between the two letters it compares', () => {
		const rows = {
			query_row: 'MVHLTPVEK',
			middle: '|||||| ||',
			target_row: 'MVHLTPEEK',
			query_start: 1,
			target_start: 1
		};
		const [query, middle, target] = alignmentText(rows, 'Търсена', 'База').split('\n');
		const at = query.indexOf('MVHL');
		expect(target.indexOf('MVHL')).toBe(at);
		expect(middle.slice(at)).toBe(rows.middle);
		expect(middle.slice(0, at).trim()).toBe('');
	});
});
