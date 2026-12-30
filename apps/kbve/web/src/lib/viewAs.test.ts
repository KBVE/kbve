// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { STAFF_API, setViewAs } from './viewAs';

afterEach(() => {
	localStorage.clear();
	sessionStorage.clear();
});

describe('STAFF_API', () => {
	it.each([
		'/dashboard/argo/proxy/api/v1/applications',
		'/dashboard/clickhouse/v1/alerts/firing',
		'/__dashproxy/dashboard/clickhouse/v1/stats',
		'/__dashproxy/dashboard/edge/proxy/health',
		'/dashboard/vm/vnc-info/win',
		'/dashboard/kasm/scale/firefox',
		'/api/v1/groups',
		'/api/v1/product/recent',
		'/api/v1/store/staff/orders',
		'/api/v1/me/staff',
	])('refuses %s', (path) => expect(STAFF_API.test(path)).toBe(true));

	it.each([
		'/dashboard/argo/',
		'/dashboard/gameops/rows/',
		'/dashboard/orders/',
		'/api/v1/store/products',
		'/api/v1/store/me/orders',
		'/api/v1/wallet/me/balance',
		'/api/v1/ingest/events',
		'/api/v1/mc/players',
		'/api/v1/me',
		'/data/dashboard/security.json',
	])('lets a member have %s', (path) => expect(STAFF_API.test(path)).toBe(false));
});

describe('setViewAs', () => {
	it('drops the figures staff saved and keeps the session', () => {
		for (const key of [
			'argo:applications',
			'cache:storage:longhorn',
			'cache:dashboard:argo-summary:v3',
			'cache:profile:me',
			'cache:staff:perms',
			'starlight-theme',
			'sb-auth-token',
		])
			localStorage.setItem(key, 'x');
		const reload = vi.fn();
		setViewAs('member', reload);
		expect(Object.keys(localStorage).sort()).toEqual([
			'cache:profile:me',
			'cache:staff:perms',
			'sb-auth-token',
			'starlight-theme',
		]);
		expect(sessionStorage.getItem('kbve:view-as')).toBe('member');
		expect(reload).toHaveBeenCalledOnce();
		setViewAs('staff', reload);
		expect(sessionStorage.getItem('kbve:view-as')).toBeNull();
	});
});
