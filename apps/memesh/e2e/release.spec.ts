import { test, expect } from '@playwright/test';
import { readFileSync } from 'fs';
import { resolve, dirname } from 'path';
import { fileURLToPath } from 'url';

// docs/project/memesh-web.mdx is where a release is written down and
// version.toml its committed copy; `sync.sh stamp` writes it into Cargo.toml at
// build time, so the footer and /api/health report the build being served.
const workspaceRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../../..');

function versionFrom(path: string): string {
	const text = readFileSync(resolve(workspaceRoot, path), 'utf-8');
	const match = text.match(/^\s*"?version"? *[:=] *"([^"]+)"/m);
	expect(match, `no version line in ${path}`).not.toBeNull();
	return match![1];
}

const RELEASE = versionFrom('apps/memesh/version.toml');

test.describe('release version', () => {
	test('the project doc records the version that is published', () => {
		expect(versionFrom('docs/project/memesh-web.mdx')).toBe(RELEASE);
	});

	test('the server reports it', async ({ request }) => {
		const response = await request.get('/api/health');
		expect(response.status()).toBe(200);
		expect((await response.json()).version).toBe(RELEASE);
	});

	test('the footer shows it', async ({ page }) => {
		await page.goto('/');
		await expect(page.locator('.mf-version').first()).toHaveText(`v${RELEASE}`);
	});
});
