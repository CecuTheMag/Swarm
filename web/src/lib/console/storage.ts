// Sizes and counts in words, as the console says them (spec 0039).
const number = (n: number, digits = 0) =>
	n.toLocaleString('bg-BG', { maximumFractionDigits: digits, useGrouping: 'always' });

/** 1 536 000 → "1,5 MB". */
export function bytesText(bytes: number): string {
	if (bytes < 1000) return `${number(bytes)} B`;
	const units = ['KB', 'MB', 'GB', 'TB'];
	let value = bytes / 1000;
	let i = 0;
	// 999.95 KB would be shown as 1000 KB.
	while (value >= 999.5 && i < units.length - 1) {
		value /= 1000;
		i++;
	}
	return `${number(value, value < 10 ? 1 : 0)} ${units[i]}`;
}

export const countText = (n: number, one: string, many: string) =>
	`${number(n)} ${n === 1 ? one : many}`;
