import { QueryClient, type Query } from '@tanstack/react-query';
import { expect, it, vi } from 'vitest';

vi.mock('@kbve/droid/storage', () => ({ droidStorage: vi.fn() }));
const { shouldPersist } = await import('./persister');

it('saves the account but not gigs or applications', () => {
	const client = new QueryClient();
	const saved = (key: string) => {
		client.setQueryData([key, 'x'], {});
		return shouldPersist(client.getQueryCache().find({ queryKey: [key, 'x'] }) as Query);
	};
	expect(saved('auth-me')).toBe(true);
	for (const key of ['gig', 'gigs', 'my-gigs', 'gig-applications', 'my-gig-applications'])
		expect(saved(key)).toBe(false);
});
