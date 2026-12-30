import { z } from 'zod';
import { esc } from '../dashboard/html';
import { CREDITS_PER_DOLLAR, dollars } from './contractView';

export const JOBS_URL = 'https://jobs.kbve.com';

/** What a card reads of a gig on the job board's `GET /api/gigs`. */
const GigSchema = z.object({
	id: z.string(),
	title: z.string(),
	summary: z.string(),
	budget_type: z.number(),
	budget_min: z.number(),
	budget_max: z.number(),
	currency: z.string(),
	location_pref: z.number(),
	poster: z.object({ handle: z.string(), org_name: z.string() }).nullable(),
});
export const GigListSchema = z.object({ gigs: z.array(GigSchema) });
export type Gig = z.infer<typeof GigSchema>;

const FIXED = 1;
const HOURLY = 3;
const LOCATION = ['Remote', 'On-site', 'Hybrid'];

/** Budgets are stored in cents; a contract is paid in credits at the peg. */
export function gigPrice(g: Pick<Gig, 'budget_type' | 'budget_min' | 'budget_max' | 'currency'>): { price: string; credits: string } {
	if (g.budget_type === 0 || !g.budget_max) return { price: 'Budget not named', credits: '' };
	const single = g.budget_type === FIXED || !g.budget_min || g.budget_min === g.budget_max;
	const ends = single ? [g.budget_min || g.budget_max] : [g.budget_min, g.budget_max];
	const upTo = g.budget_type !== FIXED && !g.budget_min ? 'Up to ' : '';
	const per = g.budget_type === HOURLY ? '/hr' : '';
	if (g.currency !== 'USD')
		return { price: `${upTo}${ends.map((c) => (c / 100).toLocaleString('en-US')).join('–')} ${g.currency}${per}`, credits: '' };
	const credits = ends.map((c) => c * (CREDITS_PER_DOLLAR / 100));
	return {
		price: `${upTo}${credits.map(dollars).join('–')}${per}`,
		credits: `${upTo}${credits.map((n) => n.toLocaleString('en-US')).join('–')} credits${per}`,
	};
}

export function gigCardHtml(g: Gig): string {
	const { price, credits } = gigPrice(g);
	const by = [g.poster?.org_name || g.poster?.handle, LOCATION[g.location_pref]].filter(Boolean).join(' · ');
	return `<li class="mkt-card"><a class="mkt-card__link mkt-gig" href="${JOBS_URL}/gigs/${esc(encodeURIComponent(g.id))}"><span class="mkt-gig__title">${esc(g.title)}</span><span class="mkt-gig__summary">${esc(g.summary)}</span><span class="mkt-gig__foot"><span class="mkt-price__value">${esc(price)}</span><span class="mkt-price__label">${esc(credits)}</span><span class="mkt-price__label">${esc(by)}</span></span></a></li>`;
}
