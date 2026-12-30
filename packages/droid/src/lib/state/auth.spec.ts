import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import {
	$auth,
	$isStaff,
	$staffAccount,
	AuthPresets,
	VIEW_AS_KEY,
	setAuth,
	resetAuth,
} from './auth';

beforeEach(() => {
	resetAuth();
	// resetAuth sets tone to 'anon', restore to default 'loading' for clean tests
	$auth.set({
		tone: 'loading',
		name: '',
		avatar: undefined,
		id: '',
		error: undefined,
	});
});

describe('Auth state', () => {
	it('starts with loading tone', () => {
		expect($auth.get().tone).toBe('loading');
	});

	it('setAuth merges partial state', () => {
		setAuth({ tone: 'auth', name: 'Alice', id: 'u1' });

		const state = $auth.get();
		expect(state.tone).toBe('auth');
		expect(state.name).toBe('Alice');
		expect(state.id).toBe('u1');
		expect(state.avatar).toBeUndefined();
	});

	it('setAuth preserves existing fields', () => {
		setAuth({ tone: 'auth', name: 'Alice', id: 'u1' });
		setAuth({ avatar: 'https://example.com/avatar.png' });

		const state = $auth.get();
		expect(state.name).toBe('Alice');
		expect(state.avatar).toBe('https://example.com/avatar.png');
	});

	it('setAuth can set error state', () => {
		setAuth({ tone: 'error', error: 'Token expired' });

		expect($auth.get().tone).toBe('error');
		expect($auth.get().error).toBe('Token expired');
	});

	it('resetAuth clears to anon defaults', () => {
		setAuth({ tone: 'auth', name: 'Alice', id: 'u1', avatar: 'img.png' });
		resetAuth();

		const state = $auth.get();
		expect(state.tone).toBe('anon');
		expect(state.name).toBe('');
		expect(state.id).toBe('');
		expect(state.avatar).toBeUndefined();
		expect(state.error).toBeUndefined();
	});
});

describe('viewing as a member', () => {
	const view = (as: string | null) =>
		vi.stubGlobal('sessionStorage', {
			getItem: (key: string) => (key === VIEW_AS_KEY ? as : null),
		});
	afterEach(() => vi.unstubAllGlobals());

	const staff = () =>
		setAuth({ tone: 'auth', id: 'u1', flags: AuthPresets.STAFF });

	it('drops the staff flag however it is set, and nothing else', () => {
		view('member');
		staff();
		expect($auth.get()).toMatchObject({
			tone: 'auth',
			id: 'u1',
			flags: AuthPresets.USER,
		});
		expect($isStaff.get()).toBe(false);
		$auth.setKey('flags', AuthPresets.STAFF);
		expect($isStaff.get()).toBe(false);
	});

	it('still knows the account is staff, so it can switch back', () => {
		view('member');
		staff();
		setAuth({ username: 'alice' });
		setAuth({ flags: AuthPresets.USER });
		expect($staffAccount.get()).toBe(true);
	});

	it('forgets that at sign-out and for another account', () => {
		staff();
		expect($staffAccount.get()).toBe(true);
		setAuth({ id: 'u2', flags: AuthPresets.USER });
		expect($staffAccount.get()).toBe(false);
		staff();
		resetAuth();
		expect($staffAccount.get()).toBe(false);
	});

	it('leaves a member a member, and staff staff without it', () => {
		view('member');
		setAuth({ tone: 'auth', id: 'u3', flags: AuthPresets.USER });
		expect($staffAccount.get()).toBe(false);
		view(null);
		staff();
		expect($isStaff.get()).toBe(true);
	});
});
