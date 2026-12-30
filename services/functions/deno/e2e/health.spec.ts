import { describe, it, expect, beforeAll } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BASE_URL, waitForReady } from './helpers/http';
import { createBadSignatureJwt, createJwt } from './helpers/jwt';

// The image takes its version from version.toml.
function parseManifest() {
	const tomlContent = readFileSync(
		resolve(__dirname, '../version.toml'),
		'utf-8',
	);
	const version = tomlContent.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
	if (!version) throw new Error('Could not parse version from version.toml');

	const functionNames: string[] = [];
	const blocks = tomlContent.split(/\[\[functions\]\]/g).slice(1);
	for (const block of blocks) {
		const name = block.match(/^name\s*=\s*"([^"]+)"/m)?.[1];
		if (name) functionNames.push(name);
	}

	return { version, functionNames };
}

describe('Edge Runtime Health', () => {
	beforeAll(async () => {
		await waitForReady();
	});

	it('should be reachable and respond to HTTP requests', async () => {
		const res = await fetch(BASE_URL);
		expect([400, 401]).toContain(res.status);
	});

	it('should return 400 with valid JWT but no function name', async () => {
		const token = createJwt();
		const res = await fetch(BASE_URL, {
			headers: { Authorization: `Bearer ${token}` },
		});
		expect(res.status).toBe(400);
		const body = await res.json();
		expect(body.msg).toContain('missing function name in request');
	});

	const asService = () =>
		fetch(`${BASE_URL}/health`, {
			headers: { Authorization: `Bearer ${createJwt()}` },
		});

	it('should say only that it is up without auth', async () => {
		const res = await fetch(`${BASE_URL}/health`);
		expect(res.status).toBe(200);
		const body = await res.json();
		expect(body.status).toBe('ok');
		expect(Object.keys(body).sort()).toEqual(['status', 'timestamp']);
	});

	it.each([
		['anon', () => createJwt({ role: 'anon' })],
		['a member', () => createJwt({ role: 'authenticated' })],
		['an expired service token', () => createJwt({ expired: true })],
		['a forged service token', () => createBadSignatureJwt()],
		['a broken token', () => 'nope'],
	])('should name no functions to %s', async (_who, token) => {
		const res = await fetch(`${BASE_URL}/health`, {
			headers: { Authorization: `Bearer ${token()}` },
		});
		expect(res.status).toBe(200);
		expect(Object.keys(await res.json()).sort()).toEqual([
			'status',
			'timestamp',
		]);
	});

	it('should return version matching version.toml', async () => {
		const { version } = parseManifest();
		const res = await asService();
		const body = await res.json();
		expect(body.version).toBe(version);
	});

	it('should return functions array matching version.toml registry', async () => {
		const { functionNames } = parseManifest();
		const res = await asService();
		const body = await res.json();
		expect(Array.isArray(body.functions)).toBe(true);
		const returnedNames = body.functions.map(
			(f: { name: string }) => f.name,
		);
		expect(returnedNames).toEqual(functionNames);
	});

	it('should return a valid ISO timestamp in health response', async () => {
		const res = await fetch(`${BASE_URL}/health`);
		const body = await res.json();
		const parsed = new Date(body.timestamp);
		expect(parsed.getTime()).not.toBeNaN();
	});
});
