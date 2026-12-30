import { test, expect } from '@playwright/test';
import { readFileSync } from 'fs';
import { resolve, dirname } from 'path';
import { fileURLToPath } from 'url';

// The project doc and version.toml carry the release; `sync.sh stamp` writes it
// into Cargo.toml at build time, so the footer and the pod report the build
// being served.
const workspaceRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../../../../..');

function versionFrom(path: string): string {
	const text = readFileSync(resolve(workspaceRoot, path), 'utf-8');
	const match = text.match(/^version *[:=] *"([^"]+)"/m);
	expect(match, `no version line in ${path}`).not.toBeNull();
	return match![1];
}

const RELEASE = versionFrom('apps/rareicon/web/server/version.toml');

test.describe('release version', () => {
	test('the project doc records the version that is published', () => {
		expect(versionFrom('docs/project/rareicon-web.mdx')).toBe(RELEASE);
	});

	test('the footer shows it', async ({ page }) => {
		await page.goto('/');
		await expect(page.locator('.ri-footer__version').first()).toHaveText(
			`web v${RELEASE}`,
		);
		await expect(page.locator('[data-server-version]')).toHaveText(
			/^server (v\d+\.\d+\.\d+|offline)$/,
		);
	});

	test('the server reports it', async ({ request }) => {
		const response = await request.get('/health');
		expect(response.status()).toBe(200);
		expect((await response.json()).version).toBe(RELEASE);
	});
});
