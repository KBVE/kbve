import { create } from 'zustand';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { openUrl } from '@tauri-apps/plugin-opener';
import {
	authApi,
	onAuthCallback,
	toAuthUser,
	type AuthUser,
	type Provider,
	type Refreshed,
	type Session,
} from '@kbve/tauri';
import { useKbveProfileStore } from './kbveProfile';
import { loadSession, saveSession } from '../lib/persist';
import type { WebSession } from '../bindings';

const LOOPBACK_EVENT = 'auth://callback';
/** The native side dropped the session: Supabase ended it outside a refresh. */
const ENDED_EVENT = 'auth://ended';
const ENDED_ERROR = 'Your sign-in is no longer valid. Sign in again.';
const SIGN_IN_WAIT_MS = 5 * 60 * 1000;

let signInTimer: ReturnType<typeof setTimeout> | null = null;
let attempt = 0;
/** The 127.0.0.1 listener of the live attempt; callbacks from any other are dropped. */
let loopback: { attempt: number; origin: string } | null = null;
/** Completions swap the one native session, so they run one after another. */
let settling: Promise<void> = Promise.resolve();
/** Counts sign-ins and sign-outs; what was begun under an older count may not write. */
let held = 0;
let writing: Promise<void> = Promise.resolve();

/** Saves one after another, so the last one asked for is what stays on disk. */
function save(session: Session | null): Promise<void> {
	const run = writing.then(() => saveSession(session));
	writing = run.catch(() => undefined);
	return run;
}

function stopWaiting(): void {
	if (signInTimer) clearTimeout(signInTimer);
	signInTimer = null;
}

/** The provider's own refusal, when it redirected with one instead of tokens. */
function callbackError(url: string): string | null {
	const params = new URLSearchParams(url.split(/[#?]/).slice(1).join('&'));
	return params.get('error_description') ?? params.get('error');
}

function nowSecs(): number {
	return Math.floor(Date.now() / 1000);
}

const RETRY_FIRST_MS = 5_000;
const RETRY_MAX_MS = 60_000;
/** How long a caller is held back for a refresh before the token held now is judged. */
const PATIENCE_MS = 3_000;

let retryTimer: ReturnType<typeof setTimeout> | null = null;
let retries = 0;

function retryNow(): void {
	retries = 0;
	void freshAccess(true);
}

function stopRetrying(): void {
	if (retryTimer) clearTimeout(retryTimer);
	retryTimer = null;
	retries = 0;
	window.removeEventListener('online', retryNow);
}

function retryLater(): void {
	if (retryTimer) clearTimeout(retryTimer);
	const delay = Math.min(RETRY_MAX_MS, RETRY_FIRST_MS * 2 ** retries++);
	retryTimer = setTimeout(() => void freshAccess(true), delay);
	window.addEventListener('online', retryNow);
}

let refreshing: Promise<boolean> | null = null;

/** Refreshes and saves the session when near expiry, or always with `force`; one refresh at a time. */
export function freshAccess(force = false): Promise<boolean> {
	const { session } = useAuthStore.getState();
	if (!session) return Promise.resolve(false);
	if (!force && session.expires_at && session.expires_at - 300 > nowSecs())
		return Promise.resolve(true);
	refreshing ??= refresh().finally(() => {
		refreshing = null;
		if (useAuthStore.getState().waiting) retryLater();
	});
	return refreshing;
}

/** What a caller that needs the token gets; `waiting` is signed in with none usable, and being retried. */
export type Access =
	{ kind: 'held'; session: Session } | { kind: 'waiting' } | { kind: 'out' };

/**
 * The one way to a token for a request: refreshed when near its end, and never one that has run out.
 * One still valid is handed out even when its refresh got no answer.
 */
export async function access(force = false): Promise<Access> {
	if (force || !useAuthStore.getState().waiting) {
		let timer: ReturnType<typeof setTimeout> | undefined;
		await Promise.race([
			freshAccess(force),
			new Promise((done) => (timer = setTimeout(done, PATIENCE_MS))),
		]);
		clearTimeout(timer);
	}
	const { session, waiting } = useAuthStore.getState();
	if (!session) return { kind: 'out' };
	if (!session.expires_at || session.expires_at > nowSecs())
		return { kind: 'held', session };
	if (!waiting) {
		useAuthStore.setState({ waiting: true });
		if (!refreshing) retryLater();
	}
	return { kind: 'waiting' };
}

/** As `access`, but waits for the connection to come back; null when signed out. */
export async function usableSession(force = false): Promise<Session | null> {
	let got = await access(force);
	while (got.kind === 'waiting') {
		await waitingOver();
		got = await access();
	}
	return got.kind === 'held' ? got.session : null;
}

function waitingOver(): Promise<void> {
	return new Promise((done) => {
		if (!useAuthStore.getState().waiting) return done();
		const off = useAuthStore.subscribe((s) => {
			if (s.waiting) return;
			off();
			done();
		});
	});
}

async function refresh(): Promise<boolean> {
	const mine = held;
	let answer: Refreshed;
	try {
		answer = await authApi.refresh();
	} catch {
		if (mine === held) useAuthStore.setState({ waiting: true });
		return false;
	}
	if (mine !== held || answer.kind === 'superseded') return false;
	try {
		if (answer.kind === 'ended') {
			await sessionEnded();
			return false;
		}
		stopRetrying();
		useAuthStore.setState({
			session: answer.session,
			user: toAuthUser(answer.session),
			waiting: false,
		});
		await save(answer.session);
		return mine === held;
	} catch {
		return false;
	}
}

/** Supabase refused the session for good; the native side has dropped it already. */
async function sessionEnded(): Promise<void> {
	held++;
	stopRetrying();
	useAuthStore.setState((s) => ({
		session: null,
		user: null,
		waiting: false,
		restored: false,
		...(s.phase === 'authed' && {
			phase: 'anon' as const,
			error: ENDED_ERROR,
		}),
	}));
	useKbveProfileStore.getState().clear();
	await save(null);
}

/** Takes the event as said of the session held now only when the native side holds none. */
async function onEnded(): Promise<void> {
	const mine = held;
	if ((await authApi.session()) || mine !== held) return;
	await sessionEnded();
}

type AuthPhase = 'anon' | 'authing' | 'authed';

interface AuthState {
	session: Session | null;
	user: AuthUser | null;
	phase: AuthPhase;
	error: string | null;
	/** The browser sign-in page, while waiting on it, for copying or reopening. */
	link: string | null;
	/** The last refresh got no answer: still signed in, and trying again. */
	waiting: boolean;
	/** The session came from the last app run, not from a sign-in in this one. */
	restored: boolean;
	initialized: boolean;
	/** init() has finished; a stored session (if any) has been restored. */
	ready: boolean;
	init: () => Promise<void>;
	signInWith: (provider: Provider) => Promise<void>;
	cancelSignIn: () => void;
	reopenSignIn: () => Promise<void>;
	signOut: () => Promise<void>;
}

export const useAuthStore = create<AuthState>()((set, get) => ({
	session: null,
	user: null,
	phase: 'anon',
	error: null,
	link: null,
	waiting: false,
	restored: false,
	initialized: false,
	ready: false,

	init: async () => {
		if (get().initialized) return;
		set({ initialized: true });
		try {
			await initInner(set, get);
		} catch (e) {
			set({ error: String(e) });
		} finally {
			set({ ready: true });
		}
	},

	signInWith: async (provider) => {
		const mine = ++attempt;
		const current = () => mine === attempt && get().phase === 'authing';
		set({ phase: 'authing', error: null, link: null });
		stopWaiting();
		signInTimer = setTimeout(() => {
			signInTimer = null;
			if (!current()) return;
			attempt++;
			loopback = null;
			void invoke('auth_web_session_cancel');
			set({
				phase: 'anon',
				link: null,
				error: 'Sign-in timed out. Start it again from here.',
			});
		}, SIGN_IN_WAIT_MS);
		try {
			const sheet = await invoke<WebSession>('auth_web_session', {
				provider,
			});
			if (!current()) return;
			if (sheet.kind === 'done')
				return await finishSignIn(set, get, sheet.url);
			if (sheet.kind === 'cancelled') {
				stopWaiting();
				set({ phase: 'anon', error: null });
				return;
			}
			const redirect = await invoke<string>('auth_loopback');
			if (!current()) return;
			loopback = { attempt: mine, origin: new URL(redirect).origin };
			const url = await authApi.authorizeUrl(provider, redirect);
			if (!current()) return;
			set({ link: url });
			await openUrl(url);
		} catch (e) {
			if (mine !== attempt) return;
			stopWaiting();
			set({ phase: 'anon', link: null, error: String(e) });
		}
	},

	cancelSignIn: () => {
		stopWaiting();
		attempt++;
		loopback = null;
		void invoke('auth_web_session_cancel');
		if (get().phase === 'authing')
			set({ phase: 'anon', link: null, error: null });
	},

	reopenSignIn: async () => {
		const { link } = get();
		if (link) await openUrl(link);
	},

	signOut: async () => {
		get().cancelSignIn();
		held++;
		stopRetrying();
		set({
			session: null,
			user: null,
			waiting: false,
			restored: false,
			phase: 'anon',
			error: null,
			link: null,
		});
		useKbveProfileStore.getState().clear();
		await authApi.signOut();
		await save(null);
	},
}));

type SetAuth = (partial: Partial<AuthState>) => void;
type GetAuth = () => AuthState;

async function finishSignIn(
	set: SetAuth,
	get: GetAuth,
	url: string,
): Promise<void> {
	stopWaiting();
	const mine = ++attempt;
	loopback = null;
	const refused = callbackError(url);
	if (refused) {
		set({ phase: 'anon', link: null, error: refused });
		return;
	}
	set({ phase: 'authing', link: null });
	const run = settling.then(() => settle(set, get, url, mine));
	settling = run.catch(() => undefined);
	return run;
}

/** Takes the callback's session, or puts back the one held before when the attempt was dropped meanwhile. */
async function settle(
	set: SetAuth,
	get: GetAuth,
	url: string,
	mine: number,
): Promise<void> {
	const live = () => mine === attempt;
	if (!live()) return;
	let taken = false;
	let saved = false;
	try {
		const session = await authApi.complete(url);
		taken = true;
		if (live()) {
			const taking = ++held;
			await save(session);
			saved = true;
			if (live() && taking !== held) {
				set({ phase: 'anon', error: ENDED_ERROR });
				return;
			}
			if (live()) {
				stopRetrying();
				set({
					session,
					waiting: false,
					restored: false,
					user: toAuthUser(session),
					phase: 'authed',
					error: null,
				});
				return;
			}
		}
	} catch (e) {
		if (live()) set({ phase: 'anon', error: String(e) });
	}
	if (!taken) return;
	const prior = get().session;
	try {
		if (saved) await save(prior);
	} finally {
		await (prior ? authApi.restore(prior) : authApi.signOut());
	}
}

function fromLiveLoopback(url: string, phase: AuthPhase): boolean {
	return (
		phase === 'authing' &&
		loopback?.attempt === attempt &&
		url.startsWith(`${loopback.origin}/`)
	);
}

async function initInner(set: SetAuth, get: GetAuth): Promise<void> {
	const finish = (url: string) => finishSignIn(set, get, url);
	await onAuthCallback(finish);
	await listen<null>(ENDED_EVENT, () => void onEnded().catch(() => undefined));
	await listen<string>(LOOPBACK_EVENT, (e) => {
		if (fromLiveLoopback(e.payload, get().phase)) void finish(e.payload);
	});

	const mine = held;
	const stored = await loadSession();
	await settling;
	if (!stored || mine !== held) return;
	await authApi.restore(stored);
	if (mine !== held) return;
	set({
		session: stored,
		user: toAuthUser(stored),
		phase: 'authed',
		restored: true,
	});
	await access();
}
