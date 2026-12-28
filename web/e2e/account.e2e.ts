import { readFile } from 'node:fs/promises';
import { expect, test, type Page } from '@playwright/test';
import { createNetwork, deleteNetwork, signIn } from './submit.ts';

// Spec 0044 in the browser: someone asks for an account, forgets the password, changes it
// and leaves; the platform admin answers with one-time links.

const signInAs = async (page: Page, email: string, password: string) => {
	await page.goto('/login');
	await page.getByTestId('login-email').fill(email);
	await page.getByTestId('login-password').fill(password);
	await page.getByRole('button', { name: 'Влез' }).click();
};

test('from asking for an account to deleting it, without a mail service', async ({
	page: admin,
	browser
}, testInfo) => {
	test.setTimeout(120_000);
	const email = `maria-${testInfo.project.name}-${Date.now()}@school.test`;
	const context = await browser.newContext();
	const person = await context.newPage();

	/** The admin answers the person's request; returns the one-time link. */
	const answer = async () => {
		await admin.goto('/app/admin');
		const request = admin.locator(`[data-testid=access-request][data-email="${email}"]`);
		await request.getByTestId('answer-request').click();
		const link = request.getByTestId('one-time-link');
		await expect(link.getByTestId('one-time-message')).toHaveValue(/само веднъж/);
		return (await link.getAttribute('data-url'))!;
	};
	await signIn(admin);

	// Asking for access, and getting it.
	await person.goto('/login');
	await person.getByRole('link', { name: /поискай достъп/ }).click();
	await person.getByTestId('ask-email').fill(email);
	await person.getByTestId('ask-name').fill('Мария Петрова');
	await person.getByTestId('ask-note').fill('СУ „Христо Ботев“, информатика');
	await person.getByRole('button', { name: 'Изпрати' }).click();
	await expect(person.getByTestId('asked')).toBeVisible();
	await person.goto(await answer());
	await expect(person.getByTestId('invite-email')).toHaveValue(email);
	await person.getByTestId('invite-name').fill('Мария Петрова');
	await person.getByTestId('invite-password').fill('първа парола');
	await person.getByRole('button', { name: 'Създай профил' }).click();
	await expect(person).toHaveURL(/\/app$/);

	// The password is forgotten: a link sets a new one, once.
	await person.getByTestId('logout').click();
	await expect(person).toHaveURL(/\/login$/);
	await person.getByRole('link', { name: 'Забравена парола' }).click();
	await person.getByTestId('ask-email').fill(email);
	await person.getByRole('button', { name: 'Изпрати' }).click();
	await expect(person.getByTestId('asked')).toBeVisible();
	const link = await answer();
	expect(link).toContain('/password/');
	await person.goto(link);
	await person.getByTestId('new-password').fill('втора парола');
	await person.getByRole('button', { name: 'Запази и влез' }).click();
	await expect(person).toHaveURL(/\/app$/);
	await person.goto(link);
	await expect(person.getByRole('heading', { name: 'Връзката вече не важи' })).toBeVisible();

	// One's own page: the name, the password, leaving.
	await person.goto('/app');
	await person.getByTestId('my-account').click();
	await person.getByTestId('me-name').fill('Мария П.');
	await person.getByRole('button', { name: 'Запази' }).click();
	await expect(person.getByText('Името е запазено.')).toBeVisible();
	await person.getByTestId('me-current').fill('грешна парола');
	await person.getByTestId('me-password').fill('трета парола');
	await person.getByRole('button', { name: 'Смени паролата' }).click();
	await expect(person.getByRole('alert')).toHaveText('Паролата не е вярна.');
	await person.getByTestId('me-current').fill('втора парола');
	await person.getByRole('button', { name: 'Смени паролата' }).click();
	await expect(person.getByText('Паролата е сменена.')).toBeVisible();

	// Everything kept about them, in one file (spec 0055).
	const saved = person.waitForEvent('download');
	await person.getByTestId('me-export').click();
	const file = await saved;
	expect(file.suggestedFilename()).toBe('royak-my-data.json');
	const mine = JSON.parse(await readFile(await file.path(), 'utf8'));
	expect([mine.email, mine.name]).toEqual([email, 'Мария П.']);

	await person.getByRole('button', { name: 'Искам да изтрия профила си' }).click();
	await person.getByTestId('me-confirm').fill('трета парола');
	await person.getByTestId('me-delete').click();
	await expect(person).toHaveURL(/\/$/);
	await signInAs(person, email, 'трета парола');
	await expect(person.getByRole('alert')).toHaveText('Грешен имейл или парола.');
	await context.close();
});

test('whoever has one network lands in it, and still finds the list', async ({
	page: owner,
	browser
}, testInfo) => {
	const name = `Кабинет ${testInfo.project.name} ${Date.now()}`;
	const { url } = await createNetwork(owner, name);
	await owner.goto(`${url}/members`);
	await owner.getByTestId('create-invite').click();
	const invite = await owner.getByTestId('invite-link').inputValue();

	const context = await browser.newContext();
	const person = await context.newPage();
	const email = `ivan-${testInfo.project.name}-${Date.now()}@school.test`;
	await person.goto(invite);
	await person.getByTestId('invite-email').fill(email);
	await person.getByTestId('invite-name').fill('Иван');
	await person.getByTestId('invite-password').fill('първа парола');
	await person.getByRole('button', { name: 'Създай профил' }).click();
	await expect(person.getByTestId('network-title')).toHaveText(name);
	await person.getByTestId('logout').click();
	await expect(person).toHaveURL(/\/login$/);

	await signInAs(person, email, 'първа парола');
	await expect(person.getByTestId('network-title')).toHaveText(name);
	await person.getByRole('link', { name: 'Нова мрежа' }).click();
	await expect(person.getByTestId('network-tile')).toHaveCount(1);
	await expect(person.getByTestId('new-network-name')).toBeVisible();
	await context.close();
	await deleteNetwork(owner, url);
});

test('the pages of an account fit a small phone', async ({ page }) => {
	await page.setViewportSize({ width: 320, height: 640 });
	await signIn(page);
	// The links to one's own page and the administration stand side by side, or wrap.
	await page.getByTestId('my-account').scrollIntoViewIfNeeded();
	const [me, admin] = await Promise.all(
		['/app/me', '/app/admin'].map((to) => page.locator(`aside a[href="${to}"]`).boundingBox())
	);
	expect(admin!.x + admin!.width <= me!.x || admin!.y + admin!.height <= me!.y).toBe(true);
	for (const path of [
		'/access',
		'/access?for=password',
		'/password/none',
		'/app/me',
		'/app/admin'
	]) {
		await page.goto(path);
		await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
		const wider = await page.evaluate(
			() => document.documentElement.scrollWidth - document.documentElement.clientWidth
		);
		expect(wider, path).toBeLessThanOrEqual(0);
	}
});
