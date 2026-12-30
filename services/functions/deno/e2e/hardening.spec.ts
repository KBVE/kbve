import { describe, it, expect, beforeAll } from 'vitest';
import { BASE_URL, waitForReady } from './helpers/http';
import { createJwt } from './helpers/jwt';

describe('Vault Reader — Input Hardening', () => {
	let serviceToken: string;

	beforeAll(async () => {
		await waitForReady();
		serviceToken = createJwt({ role: 'service_role' });
	});

	const post = (body: Record<string, unknown>) =>
		fetch(`${BASE_URL}/vault-reader`, {
			method: 'POST',
			headers: {
				'Content-Type': 'application/json',
				Authorization: `Bearer ${serviceToken}`,
			},
			body: JSON.stringify(body),
		});

	it('should reject get command with non-UUID secret_id', async () => {
		const res = await post({
			command: 'get',
			secret_id: 'not-a-uuid',
		});
		expect(res.status).toBe(400);
		const body = await res.json();
		expect(body.error).toContain('UUID');
	});

	it('should reject set command with invalid secret_name format', async () => {
		const res = await post({
			command: 'set',
			secret_name: 'has spaces and $pecial',
			secret_value: 'some-value',
		});
		expect(res.status).toBe(400);
		const body = await res.json();
		expect(body.error).toContain('secret_name');
	});

	it('should reject set command with illegal chars in secret_name', async () => {
		const res = await post({
			command: 'set',
			secret_name: 'name<script>',
			secret_value: 'some-value',
		});
		expect(res.status).toBe(400);
		const body = await res.json();
		expect(body.error).toContain('secret_name');
	});
});

describe('Meme Admin — SSRF Protection', () => {
	let serviceToken: string;

	beforeAll(async () => {
		await waitForReady();
		serviceToken = createJwt({ role: 'service_role' });
	});

	const post = (body: Record<string, unknown>) =>
		fetch(`${BASE_URL}/meme`, {
			method: 'POST',
			headers: {
				'Content-Type': 'application/json',
				Authorization: `Bearer ${serviceToken}`,
			},
			body: JSON.stringify(body),
		});

	const VALID_AUTHOR = '00000000-0000-0000-0000-000000000001';

	it('should reject asset_url pointing to localhost', async () => {
		const res = await post({
			command: 'admin.create',
			author_id: VALID_AUTHOR,
			asset_url: 'https://localhost/admin',
		});
		expect(res.status).toBe(400);
		const body = await res.json();
		expect(body.error).toContain('private');
	});

	it('should reject asset_url pointing to 127.0.0.1', async () => {
		const res = await post({
			command: 'admin.create',
			author_id: VALID_AUTHOR,
			asset_url: 'https://127.0.0.1/secret',
		});
		expect(res.status).toBe(400);
		const body = await res.json();
		expect(body.error).toContain('private');
	});

	it('should reject asset_url pointing to cloud metadata (169.254.x)', async () => {
		const res = await post({
			command: 'admin.create',
			author_id: VALID_AUTHOR,
			asset_url: 'https://169.254.169.254/latest/meta-data/',
		});
		expect(res.status).toBe(400);
		const body = await res.json();
		expect(body.error).toContain('private');
	});

	it('should reject asset_url pointing to RFC 1918 (10.x)', async () => {
		const res = await post({
			command: 'admin.create',
			author_id: VALID_AUTHOR,
			asset_url: 'https://10.0.0.1/internal',
		});
		expect(res.status).toBe(400);
		const body = await res.json();
		expect(body.error).toContain('private');
	});

	it('should reject asset_url pointing to RFC 1918 (192.168.x)', async () => {
		const res = await post({
			command: 'admin.create',
			author_id: VALID_AUTHOR,
			asset_url: 'https://192.168.1.1/admin',
		});
		expect(res.status).toBe(400);
		const body = await res.json();
		expect(body.error).toContain('private');
	});

	it('should reject HTTP (non-HTTPS) asset_url', async () => {
		const res = await post({
			command: 'admin.create',
			author_id: VALID_AUTHOR,
			asset_url: 'http://example.com/meme.png',
		});
		expect(res.status).toBe(400);
		const body = await res.json();
		expect(body.error).toContain('HTTPS');
	});

	it('should reject thumbnail_url pointing to private IP', async () => {
		const res = await post({
			command: 'admin.create',
			author_id: VALID_AUTHOR,
			asset_url: 'https://example.com/meme.png',
			thumbnail_url: 'https://172.16.0.1/thumb.png',
		});
		expect(res.status).toBe(400);
		const body = await res.json();
		expect(body.error).toContain('private');
	});

	it('should reject source_url pointing to private IP', async () => {
		const res = await post({
			command: 'admin.create',
			author_id: VALID_AUTHOR,
			asset_url: 'https://example.com/meme.png',
			source_url: 'https://10.255.255.1/source',
		});
		expect(res.status).toBe(400);
		const body = await res.json();
		expect(body.error).toContain('private');
	});
});
