import { describe, expect, it, vi } from 'vitest';
import { loadSpecs, staffNote, type Source } from './staffSpecs';

const SOURCES: Source[] = [
	{ slug: 'fc', title: 'Firecracker', url: '/fc/openapi.json', staff: true },
	{ slug: 'rows', title: 'ROWS', url: '/rows/openapi.json', staff: true, server: '/rows/beta' },
];

const answer = (by: (url: string) => Response) =>
	vi.fn(async (url: unknown) => by(String(url))) as unknown as typeof fetch;

describe('loadSpecs', () => {
	it('asks with the session and points a spec at the server given for it', async () => {
		const get = answer(() => Response.json({ openapi: '3.1.0', servers: [{ url: 'http://localhost' }] }));
		const got = await loadSpecs(SOURCES, 't', '/dev', get);
		expect(vi.mocked(get).mock.calls.map((c) => c[0])).toEqual(['/dev/fc/openapi.json', '/dev/rows/openapi.json']);
		expect(vi.mocked(get).mock.calls[0][1]!.headers).toEqual({ Authorization: 'Bearer t' });
		expect(got[0].content['servers']).toEqual([{ url: 'http://localhost' }]);
		expect(got[1].content['servers']).toEqual([{ url: '/dev/rows/beta' }]);
		expect(staffNote(SOURCES, got)).toBe('');
	});

	it('asks for an open spec without one, and keeps which opens first', async () => {
		const get = answer(() => Response.json({ openapi: '3.1.0' }));
		const got = await loadSpecs([{ title: 'KBVE', url: '/api/openapi.json', default: true }], null, '', get);
		expect(vi.mocked(get).mock.calls[0][1]!.headers).toEqual({});
		expect(got).toEqual([{ slug: undefined, title: 'KBVE', default: true, content: { openapi: '3.1.0' } }]);
	});

	it('leaves out a refused or broken spec and names it', async () => {
		const get = answer((u) => (u.includes('rows') ? new Response('', { status: 403 }) : new Response('not json')));
		const got = await loadSpecs(SOURCES, 't', '', get);
		expect(got).toEqual([]);
		expect(staffNote(SOURCES, got)).toContain('Firecracker, ROWS');
	});

	it('asks a signed-out visitor to sign in', () => {
		expect(staffNote(SOURCES, null)).toBe('Sign in with a staff account for Firecracker and ROWS.');
		expect(staffNote([], null)).toBe('');
	});
});
