// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
	FRESH_MS,
	leftPlaying,
	liveElsewhere,
	RESUME_MS,
	Share,
	type Now,
} from './now';

const now = (o: Partial<Now> = {}): Now => ({
	id: 'abcdefghijk',
	title: 't',
	genre: 'g',
	at: 30,
	playing: true,
	when: 1000,
	...o,
});

const settle = () => new Promise((r) => setTimeout(r, 20));

describe('now', () => {
	afterEach(() => localStorage.clear());

	it('tells a player elsewhere from a page that went away playing', () => {
		expect(liveElsewhere(now(), 1000 + FRESH_MS - 1)).toBe(true);
		expect(liveElsewhere(now(), 1000 + FRESH_MS + 1)).toBe(false);
		expect(liveElsewhere(now({ left: true }), 1001)).toBe(false);
		expect(leftPlaying(now({ left: true }), 1000 + RESUME_MS - 1)).toBe(true);
		expect(leftPlaying(now({ left: true }), 1000 + RESUME_MS + 1)).toBe(false);
		expect(leftPlaying(now({ left: true, playing: false }), 1001)).toBe(false);
	});

	it('quiets the others when one starts, and passes commands to the one named', async () => {
		const quiet = vi.fn();
		const told = vi.fn();
		const a = new Share({ onTook: quiet, onCmd: told });
		const b = new Share({ onTook: vi.fn(), onCmd: vi.fn() });
		b.report({ ...now(), playing: true });
		b.send(a.me, 'next');
		await settle();
		expect(quiet).toHaveBeenCalledOnce();
		expect(told).toHaveBeenCalledWith('next');
		a.close();
		b.close();
	});

	it('leaves the record playing on the way out, but a closed pop-out stops', () => {
		const read = () => JSON.parse(localStorage.getItem('kbve:jukebox:now')!);
		const page = new Share({ onTook: vi.fn(), onCmd: vi.fn() });
		page.report(now());
		dispatchEvent(new Event('pagehide'));
		expect(read()).toMatchObject({ left: true, playing: true, at: 30 });
		page.close();
		const out = new Share({ popout: true, onTook: vi.fn(), onCmd: vi.fn() });
		out.report(now());
		dispatchEvent(new Event('pagehide'));
		expect(read()).toMatchObject({ left: true, playing: false });
		out.close();
	});
	it('says nothing for a start the browser refused', () => {
		localStorage.setItem(
			'kbve:jukebox:now',
			JSON.stringify(now({ left: true })),
		);
		const s = new Share({ onTook: vi.fn(), onCmd: vi.fn() });
		s.report({ ...now(), playing: false });
		dispatchEvent(new Event('pagehide'));
		expect(JSON.parse(localStorage.getItem('kbve:jukebox:now')!)).toMatchObject(
			{ left: true, playing: true, when: 1000 },
		);
		s.close();
	});
});
