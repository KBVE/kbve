import { test, expect } from '@playwright/test';
import { readFileSync } from 'fs';
import { resolve, dirname } from 'path';
import { fileURLToPath } from 'url';

// The expectations are read from the same facts.json and catalog the pages
// render from, so a mode renamed or a trade added in the game moves the test
// with it. A hard-coded copy here would be one more list to drift.
const workspaceRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../../../../..');

const json = <T>(path: string): T => JSON.parse(readFileSync(resolve(workspaceRoot, path), 'utf-8')) as T;

type Named = { ref: string; name: string };
type Facts = {
	modes: { ref: string; name_key: string }[];
	war_sim: { squads_per_side: number; bodies_per_squad: number; generals_per_side: number };
	professions: Named[];
	callings: Named[];
	steam_apps: { app_id: number; role: 'full' | 'demo'; platforms: string[] }[];
};
type Tree = { [key: string]: string | Tree };

const facts = json<Facts>('apps/rareicon/web/astro/src/data/facts.json');
const catalog = json<Tree>('schemas/i18n/locales/en/game.rareicon.json');

const word = (key: string): string => {
	let at: string | Tree = catalog;
	for (const part of key.split('.')) {
		if (typeof at === 'string') break;
		at = at[part];
	}
	expect(typeof at, `game.rareicon.json has no ${key}`).toBe('string');
	return at as string;
};

const NUMBERS = [
	'zero', 'one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine', 'ten',
	'eleven', 'twelve', 'thirteen', 'fourteen', 'fifteen', 'sixteen', 'seventeen',
	'eighteen', 'nineteen', 'twenty',
];
const spell = (n: number): string => NUMBERS[n] ?? String(n);
const capital = (text: string): string => text.charAt(0).toUpperCase() + text.slice(1);

// The page's own words for a platform ref; a ref missing here is a platform the
// site has to learn to name before it can claim it.
const PLATFORMS: Record<string, string> = {
	windows: 'Windows',
	linux: 'Linux',
	'macos-arm64': 'macOS on Apple silicon',
};

test.describe('landing reads the game facts', () => {
	test.beforeEach(async ({ page }) => {
		await page.goto('/');
	});

	test('War Sim states its size in words', async ({ page }) => {
		const war = facts.war_sim;
		const statement = `${capital(spell(war.squads_per_side))} squads of ${spell(war.bodies_per_squad)} a side, ${spell(war.generals_per_side)} generals`;
		const section = page.locator('section', { has: page.getByRole('heading', { name: statement }) });
		await expect(section).toBeVisible();
		await expect(section).toContainText(word('front.war'));
	});

	test('the modes are listed by their menu names, in menu order', async ({ page }) => {
		const names = facts.modes.map((m) => word(m.name_key));
		await expect(
			page.getByRole('heading', { name: `${capital(spell(names.length))} ways into the world` }),
		).toBeVisible();
		await expect(page.locator('.ri-modes dt')).toHaveText(names);
	});

	test('every trade and calling is named', async ({ page }) => {
		const trades = facts.professions.map((p) => p.name);
		const callings = facts.callings.map((c) => c.name);
		await expect(
			page.getByRole('heading', {
				name: `${capital(spell(trades.length))} trades, ${spell(callings.length)} callings`,
			}),
		).toBeVisible();
		await expect(page.getByRole('list', { name: 'Trades' }).getByRole('listitem')).toHaveText(trades);
		await expect(page.getByRole('list', { name: 'Callings' }).getByRole('listitem')).toHaveText(callings);
	});
});

test.describe('/steam/ reads the game facts', () => {
	for (const app of facts.steam_apps) {
		test(`links to the store page of the ${app.role} app ${app.app_id}`, async ({ page }) => {
			await page.goto('/steam/');
			const links = page.locator(`a[href^="https://store.steampowered.com/app/${app.app_id}/"]`);
			await expect(links.first(), `no link a visitor can follow to Steam app ${app.app_id}`).toBeAttached();
		});
	}

	test('the demo row names every platform the demo ships for', async ({ page }) => {
		const demo = facts.steam_apps.find((a) => a.role === 'demo');
		expect(demo, 'facts.json has no demo app').toBeDefined();
		await page.goto('/steam/');
		const row = page.getByRole('row', { name: new RegExp(`Steam app ${demo!.app_id}`) });
		await expect(row).toBeVisible();
		for (const platform of demo!.platforms) {
			const label = PLATFORMS[platform];
			expect(label, `no label for the Steam platform ${platform}`).toBeDefined();
			await expect(row).toContainText(label);
		}
	});
});
