// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { guardMemberLinks } from './profile-links';

const page = (...links: [kind: string, handle: string, href: string][]) => {
	document.body.innerHTML = `<ul>${links
		.map(([k, h, href]) => `<li><a data-member-link data-kind="${k}" data-handle="${h}" href="${href}">x</a></li>`)
		.join('')}</ul>`;
	return document.body;
};

describe('guardMemberLinks', () => {
	it('keeps a link whose href its kind and handle build', () => {
		const root = page(['github', 'kbve', 'https://github.com/kbve']);
		expect(guardMemberLinks(root)).toBe(0);
		expect(root.querySelector('a')!.rel).toContain('noopener');
	});

	it('drops a link whose href went anywhere else', () => {
		const root = page(
			['github', 'kbve', 'https://evil.example/kbve'],
			['github', 'kbve', 'javascript:alert(1)'],
			['website', 'evil.example', 'https://evil.example'],
			['x', 'a.b', 'https://x.com/a.b'],
			['github', 'kbve', 'https://github.com/kbve'],
		);
		expect(guardMemberLinks(root)).toBe(4);
		expect(root.querySelectorAll('a')).toHaveLength(1);
	});

	it('removes only the link when its list item is outside the profile', () => {
		document.body.innerHTML = `<ul><li id="page"><div class="pf"><a data-member-link data-kind="github" data-handle="kbve" href="https://evil.example">x</a></div></li></ul>`;
		expect(guardMemberLinks(document.querySelector('.pf')!)).toBe(1);
		expect(document.getElementById('page')).not.toBeNull();
	});

	it('leaves a link the page made itself alone', () => {
		document.body.innerHTML = `<ul><li><a href="/forum/">Forum</a></li></ul>`;
		expect(guardMemberLinks(document.body)).toBe(0);
		expect(document.querySelectorAll('a')).toHaveLength(1);
	});
});
