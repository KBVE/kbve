import { describe, expect, it } from 'vitest';
import corpus from './fixtures/profile-links.json';
import {
	PROFILE_LINK_SITES,
	ProfileAppearanceSchema,
	ProfileLinkKinds,
	profileLinkHref,
} from '../../src/profile-schema';

const links = (...l: { kind: string; handle: string }[]) =>
	ProfileAppearanceSchema.safeParse({ links: l }).success;

describe('profile links', () => {
	it('builds the corpus the profile service is tested against', () => {
		expect(corpus.length).toBeGreaterThan(900);
		for (const c of corpus) expect(profileLinkHref(c.kind, c.handle), `${c.kind} ${JSON.stringify(c.handle)}`).toBe(c.href);
	});

	it('builds each site from its handle and nothing else', () => {
		expect(profileLinkHref('github', 'kbve')).toBe('https://github.com/kbve');
		expect(profileLinkHref('youtube', 'kb.ve')).toBe('https://www.youtube.com/@kb.ve');
		expect(profileLinkHref('itch', 'kbve')).toBe('https://kbve.itch.io');
		expect(profileLinkHref('bluesky', 'kbve.bsky.social')).toBe(
			'https://bsky.app/profile/kbve.bsky.social',
		);
	});

	it('refuses a URL, a path or a lookalike in place of a handle', () => {
		for (const [kind, handle] of [
			['github', 'https://evil.example'],
			['github', 'kbve/../evil'],
			['github', 'KBVE'],
			['x', 'a.b'],
			['bluesky', 'xn--80ak6aa92e.com'],
			['bluesky', 'kbve'],
			['itch', 'evil.example'],
			['discord', 'abc123'],
			['itch', 'www'],
			['itch', 'api'],
			['itch', 'xn--80ak6aa92e'],
			['youtube', 'KBVE'],
			['bluesky', `${'a'.repeat(63)}.${'b'.repeat(63)}.${'c'.repeat(63)}.${'d'.repeat(61)}.io`],
			['bluesky', `${'a'.repeat(64)}.com`],
			['twitch', 'a‮b'],
			['steam', 'a/b'],
		]) {
			expect(profileLinkHref(kind, handle), `${kind} ${handle}`).toBeNull();
		}
	});

	it('knows no site by an inherited name', () => {
		for (const kind of ['constructor', '__proto__', 'toString', 'website'])
			expect(profileLinkHref(kind, 'kbve')).toBeNull();
	});

	it('has a builder for every kind the proto lists', () => {
		expect(Object.keys(PROFILE_LINK_SITES).sort()).toEqual([...ProfileLinkKinds].sort());
	});

	it('takes one link per site, five at most', () => {
		expect(links({ kind: 'github', handle: 'a' }, { kind: 'x', handle: 'a' })).toBe(true);
		expect(links({ kind: 'github', handle: 'a' }, { kind: 'github', handle: 'b' })).toBe(false);
		expect(links({ kind: 'github', handle: 'https://evil.example' })).toBe(false);
		expect(
			links(
				...(['github', 'x', 'youtube', 'twitch', 'steam', 'itch'] as const).map((kind) => ({
					kind,
					handle: 'abcd',
				})),
			),
		).toBe(false);
	});

	it('refuses an extra key on a link rather than dropping it', () => {
		expect(links({ kind: 'github', handle: 'kbve', url: 'https://evil.example' } as never)).toBe(false);
	});

	it('refuses invisible, tag and filler characters in text', () => {
		const bio = (b: string) => ProfileAppearanceSchema.safeParse({ bio: b }).success;
		expect(bio('Café ☕ hi')).toBe(true);
		for (const b of ['hi\u{E0041}', '\u3164', '\u2800', 'a\u202Eb', 'a\u2065b', '\u0600x', '\u3000 '])
			expect(bio(b), JSON.stringify(b)).toBe(false);
	});

	it('wants a character that shows, and no stack of combining marks', () => {
		const bio = (b: string) => ProfileAppearanceSchema.safeParse({ bio: b }).success;
		for (const b of ['cafe\u0301', 'a\u0301\u0323\u0302', '\u2764\uFE0F', 'Vi\u1EC7t', '\u05D1\u05BC\u05B8\u05BD\u0591', '\u0E01\u0E49'])
			expect(bio(b), JSON.stringify(b)).toBe(true);
		for (const b of ['\u034F', '\u0301\u0301', '\uFE0F', '\u{E0100}', '\u17B4', ' \u20DD', 'a\u0300\u0301\u0302\u0303\u0304', 'a\u0300\u1DC0\u20D0\uFE20\u0483', 'a' + '\u0591'.repeat(5), '\u0628' + '\u0610'.repeat(5), 'a' + '\u{1D167}'.repeat(5), '\u0591', '\u{1D17B}', '\u{1D159}', '\u{16FE4}', '\uFFFC', 'a\u{E0000}'])
			expect(bio(b), JSON.stringify(b)).toBe(false);
	});

	it('holds a built URL to its site even if a template went wrong', () => {
		const { github, itch, youtube } = PROFILE_LINK_SITES;
		for (const url of [
			'https://github.com/kbve/../evil',
			'https://github.com.evil.example/kbve',
			'https://github.com/kbve?x=1',
			'https://evil.example/kbve',
			'http://github.com/kbve',
			'https://github.com/',
		])
			expect(github.href.test(url), url).toBe(false);
		expect(itch.href.test('https://evil.example.itch.io')).toBe(false);
		expect(itch.href.test('https://kbve.itch.io/game')).toBe(false);
		expect(youtube.href.test('https://www.youtube.com/kbve')).toBe(false);
	});

	it("gives every accepted handle a URL of its own site's shape and no other's", () => {
		const alpha = 'abcxyz0129-_.@/:?#%\\ KÉ‮';
		let seed = 11;
		const rnd = (n: number) => (seed = (seed * 1103515245 + 12345) % 2147483648) % n;
		const handles = ['kbve', 'kbve.bsky.social', 'a', 'abcd', 'a-b', 'a.b'];
		for (let i = 0; i < 3000; i++) {
			let h = '';
			for (let j = 1 + rnd(14); j > 0; j--) h += alpha[rnd(alpha.length)];
			handles.push(h);
		}
		let accepted = 0;
		for (const kind of ProfileLinkKinds)
			for (const handle of handles) {
				const url = profileLinkHref(kind, handle);
				if (!url) continue;
				accepted++;
				for (const [other, site] of Object.entries(PROFILE_LINK_SITES))
					expect(site.href.test(url), `${kind} ${handle} vs ${other}`).toBe(other === kind);
			}
		expect(accepted).toBeGreaterThan(30);
	});
});
