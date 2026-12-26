/** The ports of a browser test run: 7700 and 7702, or its own when `E2E_SLOT` is set. */
export function e2ePorts() {
	const slot = Number(process.env.E2E_SLOT ?? 0);
	return { slot, api: 7700 + slot * 20, site: 7702 + slot * 20 };
}
