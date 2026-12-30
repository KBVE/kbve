import { beforeEach, describe, expect, it } from 'vitest';
import { $auth } from '@kbve/droid';
import { mountNavAuth } from './nav-auth';

const SIGNED_IN = {
	tone: 'auth' as const,
	flags: 1,
	name: 'Chip',
	username: 'chip',
	avatar: undefined,
	id: 'user-1',
	error: undefined,
};

const ANON = { ...SIGNED_IN, tone: 'anon' as const, name: '', id: '' };

function mount() {
	const slot = document.createElement('div');
	document.body.append(slot);
	return { slot, teardown: mountNavAuth(slot) };
}

describe('nav auth widget', () => {
	beforeEach(() => {
		document.body.replaceChildren();
		$auth.set(ANON);
	});

	it('shows a sign-in link to a visitor with no session', () => {
		const { slot, teardown } = mount();
		const link = slot.querySelector('a.ri-nav-signin');
		expect(link?.getAttribute('href')).toBe('/auth/login/');
		teardown();
	});

	it('tells the sidebar which auth links to show once the session settles', () => {
		$auth.set({ ...ANON, tone: 'loading' });
		document.documentElement.dataset.authTone = 'anon';
		const { teardown } = mount();
		expect(document.documentElement.dataset.authTone).toBe('anon');
		$auth.set(SIGNED_IN);
		expect(document.documentElement.dataset.authTone).toBe('auth');
		$auth.set(ANON);
		expect(document.documentElement.dataset.authTone).toBe('anon');
		teardown();
	});

	it('shows a skeleton while the session is still resolving', () => {
		$auth.set({ ...ANON, tone: 'loading' });
		const { slot, teardown } = mount();
		expect(slot.querySelector('.ri-skel--circle')).not.toBeNull();
		teardown();
	});

	it('swaps to the account button when a session arrives', () => {
		const { slot, teardown } = mount();
		$auth.set(SIGNED_IN);

		const button = slot.querySelector('button.ri-nav-avatar-btn');
		expect(button).not.toBeNull();
		expect(slot.querySelector('.ri-nav-username')?.textContent).toBe('Chip');
		expect(button?.getAttribute('aria-expanded')).toBe('false');
		expect(button?.getAttribute('aria-haspopup')).toBe('true');
		// No avatar_url on the session, so the initial stands in for one.
		expect(slot.querySelector('.ri-nav-avatar--fallback')?.textContent).toBe(
			'C',
		);
		teardown();
	});

	it('opens a menu with profile and sign out, and closes on Escape', () => {
		const { slot, teardown } = mount();
		$auth.set(SIGNED_IN);
		const button = slot.querySelector<HTMLButtonElement>(
			'button.ri-nav-avatar-btn',
		)!;

		button.click();
		const menu = document.querySelector('.ri-nav-dropdown')!;
		expect(menu).not.toBeNull();
		expect(menu.getAttribute('role')).toBe('menu');
		expect(button.getAttribute('aria-expanded')).toBe('true');
		expect(
			[...menu.querySelectorAll('.ri-nav-dropdown__item')].map((a) =>
				a.getAttribute('href'),
			),
		).toEqual(['/auth/profile/', '/auth/logout/']);

		document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
		expect(document.querySelector('.ri-nav-dropdown')).toBeNull();
		expect(button.getAttribute('aria-expanded')).toBe('false');
		teardown();
	});

	it('closes the menu when the pointer goes down outside it', () => {
		const { slot, teardown } = mount();
		$auth.set(SIGNED_IN);
		slot.querySelector<HTMLButtonElement>('button.ri-nav-avatar-btn')!.click();
		expect(document.querySelector('.ri-nav-dropdown')).not.toBeNull();

		document.body.dispatchEvent(
			new MouseEvent('pointerdown', { bubbles: true }),
		);
		expect(document.querySelector('.ri-nav-dropdown')).toBeNull();
		teardown();
	});

	it('leaves an open menu alone when the store writes the same state again', () => {
		const { slot, teardown } = mount();
		$auth.set(SIGNED_IN);
		const button = slot.querySelector('button.ri-nav-avatar-btn');
		button!.dispatchEvent(new MouseEvent('click', { bubbles: true }));
		expect(document.querySelector('.ri-nav-dropdown')).not.toBeNull();

		// The gateway writes to the store more than once while it settles.
		$auth.set({ ...SIGNED_IN });
		$auth.setKey('flags', 2);

		expect(document.querySelector('.ri-nav-dropdown')).not.toBeNull();
		expect(slot.querySelector('button.ri-nav-avatar-btn')).toBe(button);
		teardown();
	});
});
