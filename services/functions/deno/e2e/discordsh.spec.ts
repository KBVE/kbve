import { describe, it, expect, beforeAll } from 'vitest';
import { BASE_URL, waitForReady } from './helpers/http';
import { createJwt } from './helpers/jwt';

describe('Discordsh — Smoke Tests', () => {
	let serviceToken: string;

	beforeAll(async () => {
		await waitForReady();
		serviceToken = createJwt({ role: 'service_role' });
	});

	const headers = () => ({
		'Content-Type': 'application/json',
		Authorization: `Bearer ${serviceToken}`,
	});

	// -- CORS --

	it('should return 200 for OPTIONS preflight without JWT', async () => {
		const res = await fetch(`${BASE_URL}/discordsh`, {
			method: 'OPTIONS',
			headers: { Origin: 'https://kbve.com' },
		});
		expect(res.status).toBe(200);
		expect(res.headers.get('access-control-allow-origin')).toBe(
			'https://kbve.com',
		);
	});

	// -- Method --

	it('should return 405 for GET requests', async () => {
		const res = await fetch(`${BASE_URL}/discordsh`, {
			method: 'GET',
			headers: { Authorization: `Bearer ${serviceToken}` },
		});
		expect(res.status).toBe(405);
		const body = await res.json();
		expect(body.error).toContain('Only POST method is allowed');
	});

	// -- Command routing --

	it('should return 400 when command is missing', async () => {
		const res = await fetch(`${BASE_URL}/discordsh`, {
			method: 'POST',
			headers: headers(),
			body: JSON.stringify({}),
		});
		expect(res.status).toBe(400);
		const body = await res.json();
		expect(body.error).toContain('command is required');
	});

	it('should return 400 for bad command format (no dot)', async () => {
		const res = await fetch(`${BASE_URL}/discordsh`, {
			method: 'POST',
			headers: headers(),
			body: JSON.stringify({ command: 'cast' }),
		});
		expect(res.status).toBe(400);
		const body = await res.json();
		expect(body.error).toContain('module.action');
	});

	it('should return 400 for unknown module', async () => {
		const res = await fetch(`${BASE_URL}/discordsh`, {
			method: 'POST',
			headers: headers(),
			body: JSON.stringify({ command: 'unknown.action' }),
		});
		expect(res.status).toBe(400);
		const body = await res.json();
		expect(body.error).toContain('Unknown module');
	});

	it('should list available modules in unknown module error', async () => {
		const res = await fetch(`${BASE_URL}/discordsh`, {
			method: 'POST',
			headers: headers(),
			body: JSON.stringify({ command: 'fake.action' }),
		});
		expect(res.status).toBe(400);
		const body = await res.json();
		expect(body.error).toContain('list');
	});

	it('should return 500 for malformed JSON body', async () => {
		const res = await fetch(`${BASE_URL}/discordsh`, {
			method: 'POST',
			headers: {
				'Content-Type': 'application/json',
				Authorization: `Bearer ${serviceToken}`,
			},
			body: '{not valid json',
		});
		expect(res.status).toBe(500);
	});
});
