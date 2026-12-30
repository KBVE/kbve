// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { bindMarketGigs } from './gigsBind';
import { GigListSchema, gigCardHtml, gigPrice, type Gig } from './gigsView';

const flush = () => new Promise((r) => setTimeout(r, 0));
const gig = (over: Partial<Gig> = {}): Gig => ({
	id: '0193a7a4-0000-7000-8000-000000000001',
	title: 'Netcode',
	summary: 'Four players',
	budget_type: 2,
	budget_min: 320_000,
	budget_max: 600_000,
	currency: 'USD',
	location_pref: 0,
	poster: { handle: 'nim', org_name: '' },
	...over,
});

function page(): HTMLElement {
	document.body.innerHTML = `<section data-market-gigs><ul data-gigs-list hidden></ul>
		<div data-gigs-note><p data-gigs-text></p><button data-gigs-retry hidden></button></div></section>`;
	return document.querySelector('[data-market-gigs]')!;
}
const q = (sel: string) => document.querySelector<HTMLElement>(sel)!;

describe('gigPrice', () => {
	it('shows cents as dollars and the credits they contract for', () => {
		expect(gigPrice(gig())).toEqual({ price: '$3,200.00–$6,000.00', credits: '3,200,000,000–6,000,000,000 credits' });
		expect(gigPrice(gig({ budget_type: 1, budget_min: 0, budget_max: 1 }))).toEqual({ price: '$0.01', credits: '10,000 credits' });
		expect(gigPrice(gig({ budget_type: 3, budget_min: 0, budget_max: 5000 }))).toEqual({ price: 'Up to $50.00/hr', credits: 'Up to 50,000,000 credits/hr' });
	});

	it('shows a fixed budget as one amount, as the job board does', () => {
		expect(gigPrice(gig({ budget_type: 1, budget_min: 100_000, budget_max: 200_000 }))).toEqual({
			price: '$1,000.00',
			credits: '1,000,000,000 credits',
		});
	});

	it('names no amount the poster did not, and no credits outside dollars', () => {
		expect(gigPrice(gig({ budget_type: 0 })).price).toBe('Budget not named');
		expect(gigPrice(gig({ budget_min: 0, budget_max: 0 })).price).toBe('Budget not named');
		expect(gigPrice(gig({ currency: 'EUR' }))).toEqual({ price: '3,200–6,000 EUR', credits: '' });
	});
});

describe('bindMarketGigs', () => {
	it('links each gig to the job board', async () => {
		const off = bindMarketGigs(page(), async () => [gig()]);
		await flush();
		expect(q('[data-gigs-list]').hidden).toBe(false);
		expect(q('[data-gigs-note]').hidden).toBe(true);
		expect(q('a').getAttribute('href')).toBe('https://jobs.kbve.com/gigs/0193a7a4-0000-7000-8000-000000000001');
		off();
	});

	it('says when there are none', async () => {
		const off = bindMarketGigs(page(), async () => []);
		await flush();
		expect(q('[data-gigs-text]').textContent).toMatch(/^No open gigs right now/);
		expect(q('[data-gigs-retry]').hidden).toBe(true);
		off();
	});

	it('offers a retry when they could not be read', async () => {
		const load = vi.fn().mockRejectedValueOnce(new Error('down')).mockResolvedValue([gig()]);
		const off = bindMarketGigs(page(), load);
		await flush();
		expect(q('[data-gigs-text]').textContent).toBe('The gigs could not be loaded.');
		q('[data-gigs-retry]').click();
		await flush();
		expect(document.querySelectorAll('[data-gigs-list] li')).toHaveLength(1);
		off();
	});

	it('writes a title as text', () => {
		expect(gigCardHtml(gig({ title: '<img src=x>' }))).not.toContain('<img');
	});

	it('reads the job board answer, extra fields and all', () => {
		expect(GigListSchema.parse({ gigs: [{ ...gig(), applicant_count: 2 }], next_cursor: null }).gigs).toHaveLength(1);
	});
});
