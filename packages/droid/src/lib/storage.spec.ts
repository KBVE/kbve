import { afterEach, describe, expect, it } from 'vitest';
import { droidStorage } from './storage';

const w = window as unknown as { kbve?: { api?: unknown } };

afterEach(() => {
	delete w.kbve;
});

describe('droidStorage', () => {
	it('returns the booted remote at once', async () => {
		const api = { dbGet: () => null };
		w.kbve = { api };
		expect(await droidStorage(10)).toBe(api);
	});

	it('waits for droid-ready', async () => {
		const pending = droidStorage(1_000);
		const api = { dbGet: () => null };
		w.kbve = { api };
		window.dispatchEvent(new CustomEvent('droid-ready'));
		expect(await pending).toBe(api);
	});

	it('gives null when droid never boots', async () => {
		expect(await droidStorage(10)).toBeNull();
	});
});
