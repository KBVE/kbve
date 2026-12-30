import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { ApiKeysPanel } from './ApiKeysPanel';
import { ApiKeysUnavailable, type ApiKey, type ApiKeysClient, type NewApiKey } from './client';

const key = (id: string, name: string): ApiKey => ({
	id,
	key_id: `${id}0000000`.slice(0, 8),
	name,
	scopes: ['mail:read'],
	created_at: '2026-11-20T00:00:00Z',
	last_used_at: null,
	expires_at: null,
});

function fakeClient(start: ApiKey[] = []) {
	let keys = [...start];
	const client = {
		list: vi.fn(async () => [...keys]),
		create: vi.fn(async (name: string, scopes: ApiKey['scopes']): Promise<NewApiKey> => {
			const made = { ...key('k9', name), scopes, key: 'kbve_k9000000_SECRET' };
			keys = [...keys, made];
			return made;
		}),
		revoke: vi.fn(async (id: string) => {
			keys = keys.filter((k) => k.id !== id);
			return true;
		}),
	};
	return client as typeof client & ApiKeysClient;
}

describe('ApiKeysPanel', () => {
	it('shows a new key once, with the scopes picked', async () => {
		const client = fakeClient();
		render(<ApiKeysPanel client={client} />);
		await screen.findByText('No keys yet.');

		fireEvent.change(screen.getByPlaceholderText('My agent'), { target: { value: 'bot' } });
		fireEvent.click(screen.getByLabelText('Send replies'));
		fireEvent.click(screen.getByRole('button', { name: 'Create key' }));

		expect(await screen.findByText('kbve_k9000000_SECRET')).toBeTruthy();
		expect(client.create).toHaveBeenCalledWith('bot', ['mail:read', 'mail:send']);

		fireEvent.click(screen.getByRole('button', { name: 'Done' }));
		expect(screen.queryByText('kbve_k9000000_SECRET')).toBeNull();
		expect(screen.getByText('kbve_k9000000_…')).toBeTruthy();
	});

	it('offers a staff scope only when the site passes it', async () => {
		render(<ApiKeysPanel client={fakeClient()} />);
		await screen.findByText('No keys yet.');
		expect(screen.queryByLabelText('Read cluster errors and logs')).toBeNull();
	});

	it('takes a staff scope a site offers', async () => {
		const client = fakeClient();
		render(<ApiKeysPanel client={client} scopes={['mail:read', 'ops:read']} />);
		await screen.findByText('No keys yet.');
		fireEvent.change(screen.getByPlaceholderText('My agent'), { target: { value: 'triage' } });
		fireEvent.click(screen.getByLabelText('Read cluster errors and logs'));
		fireEvent.click(screen.getByRole('button', { name: 'Create key' }));
		await screen.findByText('kbve_k9000000_SECRET');
		expect(client.create).toHaveBeenCalledWith('triage', ['mail:read', 'ops:read']);
	});

	it('revokes only after the second click', async () => {
		const client = fakeClient([key('k1', 'old agent')]);
		render(<ApiKeysPanel client={client} />);
		fireEvent.click(await screen.findByRole('button', { name: 'Revoke' }));
		expect(client.revoke).not.toHaveBeenCalled();

		fireEvent.click(screen.getAllByRole('button', { name: 'Revoke' })[0]);
		await waitFor(() => expect(client.revoke).toHaveBeenCalledWith('k1'));
		expect(await screen.findByText('No keys yet.')).toBeTruthy();
	});

	it('renders nothing where the database has no keys', async () => {
		const client = fakeClient();
		client.list.mockRejectedValueOnce(new ApiKeysUnavailable());
		const { container } = render(<ApiKeysPanel client={client} />);
		await waitFor(() => expect(container.innerHTML).toBe(''));
	});
});
