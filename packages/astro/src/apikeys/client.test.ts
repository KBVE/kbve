import { describe, expect, it } from 'vitest';
import { ApiKeysUnavailable, createApiKeysClient, scopesFor } from './client';

describe('createApiKeysClient', () => {
	it('calls the database functions with their parameter names', async () => {
		const calls: [string, unknown][] = [];
		const keys = createApiKeysClient(async (fn, args) => {
			calls.push([fn, args]);
			return fn === 'kbve_api_key_list' ? [] : true;
		});
		await keys.list();
		await keys.create('agent', ['mail:read']);
		await keys.revoke('id-1');
		expect(calls).toEqual([
			['kbve_api_key_list', undefined],
			['kbve_api_key_create', { p_name: 'agent', p_scopes: ['mail:read'] }],
			['kbve_api_key_revoke', { p_id: 'id-1' }],
		]);
	});

	it('reports a database without keys as unavailable, not as a failure', async () => {
		const keys = createApiKeysClient(async () => {
			throw { code: 'PGRST202', message: 'Could not find the function public.kbve_api_key_list' };
		});
		await expect(keys.list()).rejects.toBeInstanceOf(ApiKeysUnavailable);
	});

	it('reports a signed-out caller as unavailable, so no panel shows an error', async () => {
		const keys = createApiKeysClient(async () => {
			throw { code: '28000', message: 'unauthenticated' };
		});
		await expect(keys.list()).rejects.toBeInstanceOf(ApiKeysUnavailable);
	});

	it('passes other errors through', async () => {
		const keys = createApiKeysClient(async () => {
			throw { code: '54000', message: 'too many keys; revoke one first' };
		});
		await expect(keys.create('x', ['mail:read'])).rejects.toMatchObject({ code: '54000' });
	});
	it('holds ops:read to DASHBOARD_VIEW, ops:run to DASHBOARD_MANAGE, both to superadmin', () => {
		const staff = (perms: number) => scopesFor(perms).filter((s) => s.startsWith('ops:'));
		expect(staff(0)).toEqual([]);
		expect(staff(0x1)).toEqual([]);
		expect(staff(0x100 | 0x1)).toEqual(['ops:read']);
		expect(staff(0x200)).toEqual(['ops:run']);
		expect(staff(0x100 | 0x200)).toEqual(['ops:read', 'ops:run']);
		expect(staff(0x40000000)).toEqual(['ops:read', 'ops:run']);
		expect(scopesFor(0)).toContain('mail:read');
	});
});
