import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { CDPSession, Locator, Page } from '@playwright/test';

// Records a page as frames with times, and notes beside them where the pointer goes and
// what is written below the picture; compose.swift makes the video of both.

const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));

export class Recorder {
	private frames: { t: number; file: string }[] = [];
	private pointer: { t: number; x: number; y: number }[] = [];
	private clicks: number[] = [];
	private captions: { t: number; text: string }[] = [];
	private fast: { from: number; to: number; into: number }[] = [];
	private still = 0;
	private page!: Page;
	private cdp!: CDPSession;
	private at = { x: 700, y: 420 };
	private started = 0;
	/** When the recording was last paused; the time since then does not count. */
	private pausedAt: number | null = null;
	private running = true;
	private loop: Promise<void> | null = null;
	private last = '';

	private dir: string;

	constructor(dir: string) {
		this.dir = dir;
		rmSync(dir, { recursive: true, force: true });
		mkdirSync(dir, { recursive: true });
	}

	private now() {
		return (this.pausedAt ?? performance.now()) - this.started;
	}

	/** Goes on with `page`, which is ready to be seen: what happened since `pause` is cut. */
	async on(page: Page) {
		this.page = page;
		this.cdp = await page.context().newCDPSession(page);
		await page.mouse.move(this.at.x, this.at.y);
		if (this.pausedAt === null) this.started = performance.now();
		else this.started += performance.now() - this.pausedAt;
		this.pausedAt = null;
		this.pointer.push({ t: this.now(), ...this.at });
		this.running = true;
		this.last = '';
		this.loop = this.capture();
	}

	/** Ends the capture whatever happened. */
	stop() {
		this.running = false;
	}

	async pause() {
		this.running = false;
		await this.loop;
		this.pausedAt = performance.now();
		await this.cdp.detach();
	}

	private async capture() {
		while (this.running) {
			const before = this.now();
			const { data } = await this.cdp.send('Page.captureScreenshot', {
				format: 'jpeg',
				quality: 92
			});
			if (data !== this.last) {
				this.last = data;
				const file = `${String(this.frames.length).padStart(5, '0')}.jpg`;
				writeFileSync(join(this.dir, file), Buffer.from(data, 'base64'));
				this.frames.push({ t: (before + this.now()) / 2, file });
			}
			await sleep(5);
		}
	}

	/** Writes `text` below the picture, once the one before has been there long enough. */
	async say(text: string, ahead = 1100) {
		const before = this.captions.at(-1);
		if (before) await this.until(before.t + 900 + before.text.length * 42);
		this.captions.push({ t: this.now(), text });
		await sleep(ahead);
	}

	private async until(t: number) {
		// What was shown faster takes less of the viewer's time.
		const saved = this.fast
			.filter((f) => f.from >= (this.captions.at(-1)?.t ?? 0))
			.reduce((sum, f) => sum + Math.max(0, f.to - f.from - f.into), 0);
		const left = t + saved - this.now();
		if (left > 0) await sleep(left);
	}

	/** Brings `target` into the picture and the pointer onto it. */
	async point(target: Locator) {
		await target.waitFor();
		const scrolled = await target.evaluate((e) => {
			const r = e.getBoundingClientRect();
			if (r.top > 110 && r.bottom < innerHeight - 40) return false;
			e.scrollIntoView({ behavior: 'smooth', block: 'center' });
			return true;
		});
		if (scrolled) await sleep(900);
		const box = (await target.boundingBox())!;
		const to = { x: box.x + Math.min(box.width / 2, 260), y: box.y + box.height / 2 };
		const from = this.at;
		const length = 350 + Math.hypot(to.x - from.x, to.y - from.y) * 0.8;
		const start = this.now();
		for (;;) {
			const part = Math.min(1, (this.now() - start) / length);
			const eased = part < 0.5 ? 4 * part ** 3 : 1 - (-2 * part + 2) ** 3 / 2;
			this.at = { x: from.x + (to.x - from.x) * eased, y: from.y + (to.y - from.y) * eased };
			this.pointer.push({ t: this.now(), ...this.at });
			await this.page.mouse.move(this.at.x, this.at.y);
			if (part === 1) break;
			await sleep(12);
		}
		await sleep(180);
	}

	async click(target: Locator) {
		await this.point(target);
		this.clicks.push(this.now());
		await sleep(90);
		await this.page.mouse.click(this.at.x, this.at.y);
		await sleep(350);
	}

	/** Scrolls so that `target` stands below the header. */
	async show(target: Locator, block: ScrollLogicalPosition = 'center') {
		await target.waitFor();
		await target.evaluate((e, b) => e.scrollIntoView({ behavior: 'smooth', block: b }), block);
		await sleep(1000);
	}

	hold = sleep;

	/** Whatever `wait` takes is shown in at most `into` ms. */
	async faster(wait: () => Promise<unknown>, into = 3000) {
		const from = this.now();
		await wait();
		const to = this.now();
		if (to - from > into * 1.5) this.fast.push({ from, to, into });
	}

	/** The picture shown before the video is played. */
	poster() {
		this.still = this.now();
	}

	async end() {
		const last = this.captions.at(-1)!;
		await this.until(last.t + 1800 + last.text.length * 42);
		const length = this.now();
		await this.pause();
		const { frames, pointer, clicks, captions, fast, still } = this;
		writeFileSync(
			join(this.dir, 'recording.json'),
			JSON.stringify({ length, still, frames, pointer, clicks, captions, fast })
		);
	}
}
