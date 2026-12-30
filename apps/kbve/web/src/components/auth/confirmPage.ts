import { forgotHref, newLinkHref, siteOf } from '@kbve/astro/auth/confirmLink';

export interface ConfirmDeps {
	/** The fragment the page opened with, already gone from the address bar. */
	hash: string;
	supabaseUrl: string;
	go(url: string): void;
}

/**
 * Drives the parts AstroConfirmEmail.astro rendered. The click goes to GoTrue's
 * own verify address, which checks where it may return to and signs the person
 * in there, so any site that signs people up works unchanged.
 */
export function bindConfirm(root: HTMLElement, deps: ConfirmDeps): void {
	const p = new URLSearchParams(deps.hash.replace(/^#/, ''));
	const token = p.get('token_hash');
	const to = p.get('to') ?? '';
	const site = siteOf(to);
	const link = (name: string, href: string) =>
		root
			.querySelectorAll<HTMLAnchorElement>(`[data-confirm-${name}]`)
			.forEach((a) => (a.href = href));
	link('forgot', forgotHref(site));
	link('again', newLinkHref(site));
	root
		.querySelectorAll<HTMLElement>('[data-confirm-part]')
		.forEach(
			(el) => (el.hidden = el.dataset.confirmPart !== (token ? 'ask' : 'none')),
		);
	if (!token) return;

	const button = root.querySelector('button')!;
	button.addEventListener('click', () => {
		if (button.disabled) return;
		button.disabled = true;
		const query = new URLSearchParams({ token, type: 'signup', redirect_to: to });
		deps.go(`${deps.supabaseUrl}/auth/v1/verify?${query}`);
	});
}
