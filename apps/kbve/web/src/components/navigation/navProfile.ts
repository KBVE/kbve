import { loginHref } from '../auth/gateBounce';
import { atom } from 'nanostores';
import {
	$auth,
	AuthFlags,
	hasAuthFlag,
	type AuthState,
} from '@kbve/droid/state/auth';
import { peekStoredSession } from '@/lib/auth-peek';
import { settleAnonymous } from '@/lib/auth-anon';
import { scheduler } from '@/components/dashboard/binder';

export type Sheet = 'closed' | 'account' | 'signin';

/** Which of the profile's two dialogs is open; ProfileSheet.tsx draws them. */
export const $sheet = atom<Sheet>('closed');
export const $authError = atom<string | null>(null);

type Tone = AuthState['tone'];

// An error or timeout reads as a guest, who can retry sign-in from the sheet.
export const navTone = (tone: Tone, error: string | null): Tone =>
	tone === 'loading' && error ? 'anon' : tone;

export function navName(auth: AuthState, tone: Tone): string {
	if (tone === 'auth') return auth.username ? `@${auth.username}` : auth.name;
	return tone === 'loading' ? 'Loading…' : 'Guest';
}

const PROFILE_GLYPH = `<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true" style="opacity:0.8"><path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2"></path><circle cx="12" cy="7" r="4"></circle></svg>`;

const FADE_MS = 160;
const AUTH_TIMEOUT_MS = 8000;

/** What the next page paints before its scripts run; NavCluster reads it. */
interface NavMe {
	id: string;
	name: string;
	avatar?: string;
}

const NAV_ME = 'kbve:nav:me';

function rememberMe(me: NavMe | null) {
	try {
		if (me) localStorage.setItem(NAV_ME, JSON.stringify(me));
		else localStorage.removeItem(NAV_ME);
	} catch {
		/* storage off */
	}
}

function rememberedId(): string | null {
	try {
		const me = JSON.parse(localStorage.getItem(NAV_ME) || 'null') as NavMe | null;
		return me?.id ?? null;
	} catch {
		return null;
	}
}

function fadeSwap(el: HTMLElement, apply: () => void) {
	el.style.opacity = '0';
	window.setTimeout(() => {
		apply();
		el.style.opacity = '1';
	}, FADE_MS);
}

let started = false;

// supabase-js, the worker pool and the droid barrel load only when a session
// is stored or its absence cannot be proven; an anonymous visitor settles
// without them.
export function startAuth(): void {
	if (started) return;
	started = true;
	let booted = false;

	const boot = async () => {
		if (booted) return;
		booted = true;
		const [{ initSupa }, { DroidEvents }] = await Promise.all([
			import('@/lib/supa-gateway'),
			import('@kbve/droid'),
		]);

		let settled = false;
		const fail = (message: string) => {
			settle();
			$authError.set(message);
		};
		const settle = () => {
			settled = true;
			clearTimeout(timeout);
		};
		const timeout = setTimeout(() => {
			if (settled) return;
			settled = true;
			if ($auth.get().tone === 'loading') $authError.set('Auth timed out');
		}, AUTH_TIMEOUT_MS);

		DroidEvents.on('auth-ready', settle);
		DroidEvents.on('auth-error', (p: { message: string }) => fail(p.message));
		initSupa()
			.then(settle)
			.catch((e: { message?: string } | undefined) => {
				console.error('[navProfile] Initialization error:', e?.message);
				fail(e?.message ?? 'Failed to initialize Supabase');
			});
	};

	const settle = async () => {
		if (booted) return;
		const stored = await peekStoredSession();
		if (booted) return;
		if (stored === 'absent') settleAnonymous();
		else void boot();
	};

	// Another tab can sign in while this one sits anonymous.
	const recheck = () => {
		if (document.visibilityState === 'visible') void settle();
	};
	document.addEventListener('visibilitychange', recheck);
	window.addEventListener('focus', recheck);
	void settle();
}

const loadSheet = () =>
	import('./ProfileSheet').then((m) => m.mountProfileSheet());

const SHEET_FAILED = 'Account menu failed to load, try again';

/** Patches the static trigger from `$auth` and opens the sheet on click. */
export function bindNavProfile(
	root: HTMLElement,
	load: () => Promise<unknown> = loadSheet,
	navigate: (href: string) => void = (href) => window.location.assign(href),
): () => void {
	const btn = root.querySelector<HTMLElement>('#knav-profile-trigger');
	const nameEl = root.querySelector<HTMLElement>('#knav-profile-name');
	const avaEl = root.querySelector<HTMLElement>('#knav-profile-avatar');
	if (!btn) return () => {};

	// Null until the page's own first paint has been read.
	let lastName: string | null = null;
	let lastAvatar: string | undefined;

	const paint = () => {
		const auth = $auth.get();
		const html = document.documentElement;
		html.dataset.authFlags = String(auth.flags);
		if (auth.tone === 'auth' || auth.tone === 'anon')
			html.dataset.authTone = hasAuthFlag(auth.flags, AuthFlags.STAFF)
				? 'staff'
				: auth.tone;

		const tone = navTone(auth.tone, $authError.get());
		btn.setAttribute('data-auth-tone', tone);
		if (tone === 'loading') return;

		const name = navName(auth, tone);
		const avatar = auth.avatar;
		if (lastName === null) {
			lastName = nameEl?.textContent ?? '';
			lastAvatar = avaEl?.querySelector('img')?.src;
		}
		// The username lands after the session; until it does, the same
		// account's remembered @name stands.
		if (tone === 'auth' && !auth.username && rememberedId() === auth.id) return;
		rememberMe(
			tone === 'auth' && name ? { id: auth.id, name, avatar } : null,
		);

		if (nameEl && lastName !== name) {
			lastName = name;
			fadeSwap(nameEl, () => {
				nameEl.textContent = name;
			});
		}
		if (avaEl && lastAvatar !== avatar) {
			lastAvatar = avatar;
			fadeSwap(avaEl, () => {
				if (avatar) {
					const img = document.createElement('img');
					img.src = avatar;
					img.alt = name;
					avaEl.replaceChildren(img);
				} else avaEl.innerHTML = PROFILE_GLYPH;
			});
		}
	};

	const ac = new AbortController();
	const { signal } = ac;
	const warm = () => void load().catch(() => {});
	btn.addEventListener(
		'click',
		() => {
			$sheet.set('account');
			load().then(
				() => btn.removeAttribute('title'),
				(e: unknown) => {
					console.error('[navProfile] sheet failed to load:', e);
					if ($sheet.get() === 'account') $sheet.set('closed');
					btn.title = SHEET_FAILED;
					if ($auth.get().tone === 'anon') navigate(loginHref());
				},
			);
		},
		{ signal },
	);
	btn.addEventListener('pointerenter', warm, { signal, once: true });
	btn.addEventListener('focus', warm, { signal, once: true });

	const queue = scheduler(paint);
	const unsubs = [
		$auth.subscribe(queue),
		$authError.listen(queue),
		$sheet.subscribe((s) =>
			btn.setAttribute('aria-expanded', String(s === 'account')),
		),
	];

	return () => {
		ac.abort();
		unsubs.forEach((u) => u());
		$sheet.set('closed');
	};
}
