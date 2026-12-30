import { forgotHref, loginHrefOf } from '@kbve/astro/auth/confirmLink';
import {
	readResetLink,
	type ResetLink,
	type ResetResult,
} from '@kbve/astro/auth/resetPassword';

const REFUSED: Record<Exclude<ResetResult, 'done' | 'dead'>, string> = {
	weak: 'That password is too weak. Choose a longer one.',
	same: 'That is the password you have now. Choose another.',
	busy: 'Too many tries. Wait a few minutes, then try again.',
	offline: 'We could not reach the sign-in server. Try again in a moment.',
	failed: 'The password was not changed. Try again.',
};

export interface ResetDeps {
	/** The fragment the page opened with, already gone from the address bar. */
	hash: string;
	search: string;
	open(link: ResetLink): Promise<(password: string) => Promise<ResetResult>>;
}

/** Drives the parts AstroResetPassword.astro rendered. */
export function bindReset(root: HTMLElement, deps: ResetDeps): void {
	const { link, site } = readResetLink(deps.hash, deps.search);
	const form = root.querySelector('form')!;
	const button = form.querySelector('button')!;
	const alert = root.querySelector<HTMLElement>('[data-reset-error]')!;

	const show = (part: 'form' | 'done' | 'dead') =>
		root
			.querySelectorAll<HTMLElement>('[data-reset-part]')
			.forEach((el) => (el.hidden = el.dataset.resetPart !== part));
	const say = (text: string) => {
		alert.textContent = text;
		alert.hidden = !text;
	};

	root.querySelector<HTMLAnchorElement>('[data-reset-login]')!.href =
		loginHrefOf(site);
	root.querySelector<HTMLAnchorElement>('[data-reset-again]')!.href =
		forgotHref(site);
	if (!link) return show('dead');
	show('form');

	let set: ((password: string) => Promise<ResetResult>) | null = null;
	form.addEventListener('submit', async (e) => {
		e.preventDefault();
		if (button.disabled) return;
		const data = new FormData(form);
		const password = String(data.get('password') ?? '');
		if (password.length < 8) return say('Passwords are at least 8 characters.');
		if (password !== data.get('confirm'))
			return say('The two passwords do not match.');
		say('');
		button.disabled = true;
		let result: ResetResult;
		try {
			set ??= await deps.open(link);
			result = await set(password);
		} catch {
			result = 'offline';
		}
		button.disabled = false;
		if (result === 'done' || result === 'dead') {
			form.reset();
			return show(result);
		}
		say(REFUSED[result]);
	});
}
