// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from 'vitest';
import { syncRailSpaces } from './forum-rail';

const row = (href: string, label: string) =>
	`<li data-kbve-item><a data-kbve-link href="${href}"><span data-kbve-label>${label}</span></a></li>`;

beforeEach(() => {
	document.body.innerHTML = `<nav data-kbve-sidebar-root><ul>${[
		row('/forum/', 'All threads'),
		row('/forum/compose', 'New thread'),
		row('/forum/s/civics', 'Civics'),
		row('/forum/s/closed', 'Closed'),
		row('/forum/tags', 'Tags'),
	].join('')}</ul></nav>`;
	history.replaceState(null, '', '/forum/s/new-one');
});

const rail = () =>
	[...document.querySelectorAll<HTMLAnchorElement>('[data-kbve-link]')].map(
		(a) => `${a.textContent}${a.getAttribute('aria-current') ? '*' : ''}`,
	);

describe('syncRailSpaces', () => {
	it('lists the live spaces in order between New thread and Tags', () => {
		syncRailSpaces([
			{ slug: 'new-one', name: 'New one' },
			{ slug: 'civics', name: 'Civics' },
		]);
		expect(rail()).toEqual(['All threads', 'New thread', 'New one*', 'Civics', 'Tags']);
	});

	it('leaves a page without the forum group alone', () => {
		document.body.innerHTML = '<nav data-kbve-sidebar-root><ul></ul></nav>';
		syncRailSpaces([{ slug: 'x', name: 'X' }]);
		expect(rail()).toEqual([]);
	});
});
