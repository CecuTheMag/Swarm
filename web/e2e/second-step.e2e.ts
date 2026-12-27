import { createHmac } from 'node:crypto';
import { expect, test, type Page } from '@playwright/test';
import { problems } from './a11y.ts';
import { signIn } from './submit.ts';

// Spec 0052 in the browser: a code from the phone at sign-in, the recovery codes, and
// where the account is open.

/** An authenticator app, holding `key`. Codes work once, so it never shows one twice. */
function phone(key: string) {
	const bits = [...key.replaceAll(' ', '')]
		.map((c) => 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'.indexOf(c).toString(2).padStart(5, '0'))
		.join('');
	const secret = Buffer.from(bits.match(/.{8}/g)!.map((b) => parseInt(b, 2)));
	let last = 0;
	return () => {
		last = Math.max(last + 1, Math.floor(Date.now() / 30_000));
		const message = Buffer.alloc(8);
		message.writeBigUInt64BE(BigInt(last));
		const tag = createHmac('sha1', secret).update(message).digest();
		const word = tag.readUInt32BE(tag[19] & 15) & 0x7fffffff;
		return String(word % 1_000_000).padStart(6, '0');
	};
}

const password = 'парола на Ана';

/** A new account, signed in on `page`. */
async function newAccount(admin: Page, page: Page, email: string) {
	await signIn(admin);
	await admin.goto('/app/admin');
	await admin.getByTestId('admin-invite').click();
	await page.goto(await admin.getByTestId('admin-invite-link').inputValue());
	await page.getByTestId('invite-email').fill(email);
	await page.getByTestId('invite-name').fill('Ана');
	await page.getByTestId('invite-password').fill(password);
	await page.getByRole('button', { name: 'Създай профил' }).click();
	await expect(page).toHaveURL(/\/app$/);
}

const enter = async (page: Page, email: string) => {
	await page.goto('/login');
	await page.getByTestId('login-email').fill(email);
	await page.getByTestId('login-password').fill(password);
	await page.getByRole('button', { name: 'Влез' }).click();
	await expect(page.getByTestId('login-code')).toBeFocused();
};

test('a code from the phone at sign-in, and a list of where the account is open', async ({
	page: admin,
	browser
}, testInfo) => {
	test.setTimeout(120_000);
	const email = `ana-${testInfo.project.name}-${Date.now()}@school.test`;
	const contexts = await Promise.all(
		[1, 2].map(() => browser.newContext({ reducedMotion: 'reduce' }))
	);
	const [here, there] = await Promise.all(contexts.map((c) => c.newPage()));
	await newAccount(admin, here, email);

	// Turning it on, with the keyboard alone.
	await here.getByTestId('my-account').click();
	const step = here.getByTestId('second-step');
	await step.getByTestId('second-step-start').press('Enter');
	await expect(step.getByTestId('second-step-password')).toBeFocused();
	await here.keyboard.type(password);
	await here.keyboard.press('Enter');
	await expect(step.getByTestId('second-step-code')).toBeFocused();
	await expect(step.getByRole('img', { name: 'QR код за приложението' })).toBeVisible();
	expect(await problems(here)).toEqual([]);
	const code = phone((await step.getByTestId('second-step-key').textContent())!);
	await here.keyboard.type('000000');
	await here.keyboard.press('Enter');
	await expect(step.getByRole('alert')).toContainText('Кодът не е верен');
	await step.getByTestId('second-step-code').fill(code());
	await here.keyboard.press('Enter');
	const codes = step.getByTestId('recovery-codes').getByRole('listitem');
	await expect(codes).toHaveCount(10);
	const recovery = await codes.allTextContents();
	await step.getByTestId('codes-kept').click();
	await expect(step).toContainText('Неизползвани кодове за възстановяване: 10.');

	// Elsewhere the password is not enough.
	await enter(there, email);
	expect(await problems(there)).toEqual([]);
	await there.getByTestId('login-code').fill(code());
	await there.getByRole('button', { name: 'Влез' }).click();
	await expect(there).toHaveURL(/\/app$/);

	// It shows in the list, and is signed out from here.
	await here.reload();
	const sessions = here.getByTestId('session');
	await expect(sessions).toHaveCount(2);
	await expect(sessions.first()).toContainText('Тук, от');
	await sessions.last().getByRole('button').click();
	await expect(sessions).toHaveCount(1);
	await expect(here.getByText('Готово. Влезли сте само тук.')).toBeVisible();
	await there.goto('/app');
	await expect(there).toHaveURL(/\/login/);

	// Without the phone: a recovery code, once.
	const withoutPhone = async () => {
		await enter(there, email);
		await there.getByRole('button', { name: 'Телефонът не е у мен' }).click();
		await there.getByTestId('login-code').fill(recovery[0]);
		await there.getByRole('button', { name: 'Влез' }).click();
	};
	await withoutPhone();
	await expect(there).toHaveURL(/\/app$/);
	await there.getByTestId('logout').click();
	await expect(there).toHaveURL(/\/login$/);
	await withoutPhone();
	await expect(there.getByRole('alert')).toContainText('Кодът не е верен');

	// Lost with the codes: the administrator turns it off, and the password is enough.
	await admin.reload();
	const row = admin.getByRole('row').filter({ hasText: email });
	await row.getByTestId('remove-second-step').click();
	await row.getByRole('button', { name: /^Да, изключи/ }).click();
	await expect(row.getByTestId('remove-second-step')).toHaveCount(0);
	await there.goto('/login');
	await signIn(there, { email, password });
	await Promise.all(contexts.map((c) => c.close()));
});

test('an administrator without it is shown the way, and sees nobody', async ({ page }) => {
	await page.route('**/api/me', async (route) => {
		const res = await route.fetch();
		if (!res.ok()) return route.fulfill({ response: res });
		await route.fulfill({
			response: res,
			json: { ...(await res.json()), second_step_first: true }
		});
	});
	const asked: string[] = [];
	page.on('request', (r) => {
		if (new URL(r.url()).pathname.startsWith('/api/admin/')) asked.push(r.url());
	});
	await signIn(page);
	await page.goto('/app/admin');
	await page.getByTestId('second-step-first').getByRole('link').click();
	await expect(page).toHaveURL(/\/app\/me#second-step$/);
	await expect(page.getByTestId('second-step')).toBeInViewport();
	await expect(page.getByTestId('second-step')).toContainText('Нужна е, за да отворите');
	expect(asked).toEqual([]);
	await page.unrouteAll({ behavior: 'ignoreErrors' });
});
