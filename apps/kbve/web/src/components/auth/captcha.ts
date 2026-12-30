export const HCAPTCHA_SITE_KEY =
	(import.meta.env.PUBLIC_HCAPTCHA_SITE_KEY as string | undefined) ??
	'e19cf4a6-2168-49a2-88fe-716e97569e88';

interface HCaptchaApi {
	render(el: HTMLElement, opts: Record<string, unknown>): string;
	reset(id?: string): void;
}

/** The widget without React. `onToken` hears null when a solved one expires. */
export async function mountCaptcha(
	el: HTMLElement,
	onToken: (token: string | null) => void,
): Promise<() => void> {
	const w = window as unknown as {
		hcaptcha?: HCaptchaApi;
		kbveCaptchaReady?: () => void;
	};
	if (!w.hcaptcha) {
		await new Promise<void>((resolve, reject) => {
			w.kbveCaptchaReady = resolve;
			const s = document.createElement('script');
			s.src =
				'https://js.hcaptcha.com/1/api.js?render=explicit&onload=kbveCaptchaReady';
			s.async = true;
			s.onerror = () => reject(new Error('captcha did not load'));
			document.head.append(s);
		});
	}
	const id = w.hcaptcha!.render(el, {
		sitekey: HCAPTCHA_SITE_KEY,
		theme: 'dark',
		callback: (token: string) => onToken(token),
		'expired-callback': () => onToken(null),
		'error-callback': () => onToken(null),
	});
	return () => w.hcaptcha!.reset(id);
}
