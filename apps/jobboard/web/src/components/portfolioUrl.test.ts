import { describe, expect, it } from 'vitest';
import {
	itchEmbedUrl,
	safeAssetUrl,
	youtubeEmbedUrl,
	youtubeId,
	ITCH_SANDBOX,
	YOUTUBE_SANDBOX,
} from './portfolioUrl';

const ID = 'aqz-KE-bpKQ';

describe('youtubeId', () => {
	it('accepts a bare id and every supported URL form', () => {
		for (const v of [
			ID,
			`https://www.youtube.com/watch?v=${ID}&t=5`,
			`https://youtube.com/watch?v=${ID}`,
			`https://m.youtube.com/watch?v=${ID}`,
			`https://youtu.be/${ID}`,
			`https://www.youtube.com/embed/${ID}`,
			`https://www.youtube-nocookie.com/embed/${ID}`,
			`https://www.youtube.com/shorts/${ID}`,
			`HTTPS://WWW.YOUTUBE.COM/watch?v=${ID}`,
			`https://www.youtube.com./watch?v=${ID}`,
		]) {
			expect(youtubeId(v), v).toBe(ID);
		}
	});

	it('rejects ids of the wrong length or alphabet', () => {
		for (const v of [
			'',
			'short',
			`${ID}x`,
			'aqz-KE-bpK!',
			'aqz KE bpKQ',
			`${ID}/../x`,
			`${ID}?autoplay=0`,
			`${ID}"onload="x`,
		]) {
			expect(youtubeId(v), v).toBeNull();
		}
	});

	it('rejects lookalike hosts, userinfo, ports and bad schemes', () => {
		for (const v of [
			`https://youtube.com.evil.com/watch?v=${ID}`,
			`https://evilyoutube.com/watch?v=${ID}`,
			`https://evil.com/youtube.com/watch?v=${ID}`,
			`https://notyoutu.be/${ID}`,
			`https://youtube.com@evil.com/watch?v=${ID}`,
			`https://www.youtube.com@evil.com/embed/${ID}`,
			`https://user:pw@www.youtube.com/watch?v=${ID}`,
			`https://www.youtube.com:8443/watch?v=${ID}`,
			`http://www.youtube.com/watch?v=${ID}`,
			`javascript:alert(1)//youtube.com/watch?v=${ID}`,
			`data:text/html,<script>alert(1)</script>`,
			`https://www.youtube.com/watch/extra?v=${ID}`,
			`https://www.youtube.com/playlist?list=${ID}`,
		]) {
			expect(youtubeId(v), v).toBeNull();
		}
	});
});

describe('youtubeEmbedUrl', () => {
	it('rebuilds the embed from the parsed id', () => {
		expect(youtubeEmbedUrl(`https://youtu.be/${ID}?x=<script>`)).toBe(
			`https://www.youtube-nocookie.com/embed/${ID}?autoplay=1`,
		);
		expect(youtubeEmbedUrl('nope')).toBeNull();
	});
});

describe('itchEmbedUrl', () => {
	it('accepts embed and embed-upload on itch.io', () => {
		expect(
			itchEmbedUrl('https://itch.io/embed-upload/123456?color=333333'),
		).toBe('https://itch.io/embed-upload/123456?color=333333');
		expect(itchEmbedUrl('https://itch.io/embed/42')).toBe(
			'https://itch.io/embed/42',
		);
		expect(itchEmbedUrl('HTTPS://ITCH.IO./embed/42/')).toBe(
			'https://itch.io/embed/42',
		);
	});

	it('drops unknown query params and bad colors', () => {
		expect(
			itchEmbedUrl('https://itch.io/embed/42?color=zz"><x&a=b#frag'),
		).toBe('https://itch.io/embed/42');
	});

	it('rejects lookalikes, userinfo, other paths and schemes', () => {
		for (const v of [
			'https://itch.io.evil.com/embed/42',
			'https://evilitch.io/embed/42',
			'https://evil.com/itch.io/embed/42',
			'https://user.itch.io/embed/42',
			'https://itch.io@evil.com/embed/42',
			'https://itch.io:pw@evil.com/embed/42',
			'https://itch.io:8443/embed/42',
			'http://itch.io/embed/42',
			'https://itch.io/embed/abc',
			'https://itch.io/embed/42/extra',
			'https://itch.io/game/42',
			'javascript:alert(1)',
			'data:text/html,hi',
			'',
		]) {
			expect(itchEmbedUrl(v), v).toBeNull();
		}
	});
});

describe('safeAssetUrl', () => {
	it('keeps https URLs from any host', () => {
		expect(
			safeAssetUrl('https://images.unsplash.com/photo-1?w=1200&q=60'),
		).toBe('https://images.unsplash.com/photo-1?w=1200&q=60');
	});

	it('refuses everything else', () => {
		for (const v of [
			undefined,
			'',
			'http://example.com/a.png',
			'javascript:alert(1)',
			'data:image/svg+xml,<svg/>',
			'//example.com/a.png',
			'/relative.png',
			'https://user@example.com/a.png',
			'https://example.com:444/a.png',
		]) {
			expect(safeAssetUrl(v), String(v)).toBeNull();
		}
	});
});

describe('non-string input', () => {
	it('is refused rather than thrown on', () => {
		for (const v of [undefined, null, 42, {}, []]) {
			expect(youtubeId(v)).toBeNull();
			expect(youtubeEmbedUrl(v)).toBeNull();
			expect(itchEmbedUrl(v)).toBeNull();
			expect(safeAssetUrl(v)).toBeNull();
		}
	});
});

describe('sandbox', () => {
	it('never allows top navigation and gives itch pointer lock', () => {
		for (const s of [YOUTUBE_SANDBOX, ITCH_SANDBOX]) {
			expect(s).not.toContain('top-navigation');
			expect(s).toContain('allow-popups');
		}
		expect(ITCH_SANDBOX).toContain('allow-pointer-lock');
		expect(YOUTUBE_SANDBOX).not.toContain('allow-pointer-lock');
	});
});
