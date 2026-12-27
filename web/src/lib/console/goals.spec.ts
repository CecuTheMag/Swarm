import { execFileSync } from 'node:child_process';
import { describe, expect, it } from 'vitest';
import { GOALS } from './goals.ts';

/** A right answer to each goal. */
const RIGHT: Record<string, string> = {
	grades: `
def average(grades):
    return round(sum(grades) / len(grades), 2) if grades else 0
def ranking(marks):
    return sorted(((n, average(g)) for n, g in marks.items()), key=lambda r: (-r[1], r[0]))
def best(marks):
    r = ranking(marks)
    return [n for n, a in r if a == r[0][1]]
`,
	cipher: `
def encode(text, key):
    def move(c):
        if not (c.isascii() and c.isalpha()):
            return c
        a = ord('A' if c.isupper() else 'a')
        return chr((ord(c) - a + key) % 26 + a)
    return ''.join(map(move, text))
def decode(text, key):
    return encode(text, -key)
def counts(text):
    out = {}
    for c in text.lower():
        if c.isascii() and c.isalpha():
            out[c] = out.get(c, 0) + 1
    return out
def guess(text):
    found = counts(text)
    return (ord(max(found, key=found.get)) - ord('e')) % 26
`,
	calendar: `
def is_leap(y):
    return y % 4 == 0 and (y % 100 != 0 or y % 400 == 0)
def days_in(y, m):
    return 29 if m == 2 and is_leap(y) else [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m - 1]
def weekday(y, m, d):
    days = (y - 1) * 365 + (y - 1) // 4 - (y - 1) // 100 + (y - 1) // 400
    return (days + sum(days_in(y, i) for i in range(1, m)) + d - 1) % 7 + 1
def month_table(y, m):
    days = [0] * (weekday(y, m, 1) - 1) + list(range(1, days_in(y, m) + 1))
    days += [0] * (-len(days) % 7)
    return [days[i:i + 7] for i in range(0, len(days), 7)]
`
};

/** The names of the tests that pass and that fail for `module`. */
function run(module: string, tests: string): { passed: string[]; failed: string[] } {
	const script = `${module}
${tests}
import json
passed, failed = [], []
for name, test in list(globals().items()):
    if name.startswith('test_'):
        try:
            test()
            passed.append(name)
        except Exception:
            failed.append(name)
print(json.dumps({'passed': passed, 'failed': failed}))
`;
	return JSON.parse(execFileSync('python3', ['-I', '-'], { input: script, encoding: 'utf8' }));
}

describe('the ready goals', () => {
	it.each(GOALS)('$id: a right module passes every test, an empty one none', (goal) => {
		const right = run(RIGHT[goal.id], goal.tests);
		expect(right.failed).toEqual([]);
		expect(right.passed.length).toBeGreaterThan(2);
		expect(run('', goal.tests)).toEqual({ passed: [], failed: right.passed });
	});

	it.each(GOALS)('$id: the goal names every function its tests call, within the limits', (goal) => {
		for (const [, name] of goal.tests.matchAll(/def test_(\w+)\(/g))
			expect(goal.goal).toContain(`${name}(`);
		expect(new TextEncoder().encode(goal.goal).length).toBeLessThan(4096);
	});
});
