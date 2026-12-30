import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const read = (path: string) =>
	readFileSync(new URL(path, import.meta.url), 'utf8');

const OPT_IN = /@view-transition\s*\{\s*navigation:\s*auto/;

describe('view transition opt-in', () => {
	it('is inlined in the head, ahead of every other style', () => {
		const head = read('./Head.astro');
		const inline = head.search(
			/<style is:inline>\s*@view-transition\s*\{\s*navigation:\s*auto/,
		);
		expect(inline).toBeGreaterThan(-1);
		expect(inline).toBeLessThan(head.indexOf('<Font'));
		expect(inline).toBeLessThan(head.indexOf('<slot'));
	});

	it('is not left to the stylesheet, which can load too late', () => {
		expect(read('../../styles/global.css')).not.toMatch(OPT_IN);
	});
});
