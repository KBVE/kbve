import {
	forgotHref,
	loginHrefOf,
	readConfirmSite,
	type ConfirmSite,
	type NewLinkResult,
} from '@kbve/astro/auth/confirmLink';

const EMAIL_RE = /^[^\s@]+@[^\s@.]+(?:\.[^\s@.]+)+$/;

const REFUSED: Record<Exclude<NewLinkResult, 'asked'>, string> = {
	captcha: 'The captcha expired. Solve it again.',
	email: 'Enter a valid email address.',
	busy: 'Too many tries. Wait a few minutes, then ask again.',
	offline: 'We could not reach the sign-in server. Try again in a moment.',
};

export interface NewLinkDeps {
	search: string;
	mountCaptcha(
		el: HTMLElement,
		onToken: (token: string | null) => void,
	): Promise<() => void>;
	request(params: {
		email: string;
		captchaToken: string;
		site: ConfirmSite;
	}): Promise<NewLinkResult>;
}

/** Drives the form AstroNewLink.astro rendered. */
export function bindNewLink(root: HTMLElement, deps: NewLinkDeps): void {
	const site = readConfirmSite(deps.search);
	const form = root.querySelector('form')!;
	const button = form.querySelector('button')!;
	const alert = root.querySelector<HTMLElement>('[data-new-link-error]')!;
	let token: string | null = null;
	let reset = () => {};

	root.querySelectorAll<HTMLAnchorElement>('[data-new-link-login]').forEach(
		(a) => (a.href = loginHrefOf(site)),
	);
	const forgot = root.querySelector<HTMLAnchorElement>('[data-new-link-forgot]');
	if (forgot) forgot.href = forgotHref(site);

	const say = (text: string) => {
		alert.textContent = text;
		alert.hidden = !text;
	};

	deps.mountCaptcha(
		root.querySelector<HTMLElement>('[data-new-link-captcha]')!,
		(t) => (token = t),
	).then(
		(r) => (reset = r),
		() => say('The captcha could not load. Check your connection and reload.'),
	);

	form.addEventListener('submit', async (e) => {
		e.preventDefault();
		if (button.disabled) return;
		const email = String(new FormData(form).get('email') ?? '').trim();
		if (!EMAIL_RE.test(email)) return say(REFUSED.email);
		if (!token) return say('Solve the captcha first.');
		say('');
		button.disabled = true;
		const result = await deps
			.request({ email, captchaToken: token, site })
			.catch(() => 'offline' as const);
		if (result === 'asked') {
			form.hidden = true;
			root.querySelector<HTMLElement>('[data-new-link-asked]')!.hidden = false;
			return;
		}
		token = null;
		reset();
		button.disabled = false;
		say(REFUSED[result]);
	});
	button.disabled = false;
}
