// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { queryClient } from '@web/lib/queryClient';
import { FeaturedGigs, FeaturedTalent } from './Featured';
import { GigBrowser } from './GigBrowser';
import { TalentBrowser } from './TalentBrowser';

const GIG = {
	id: 'g1',
	title: 'A database gig',
	summary: '',
	budget_type: 2,
	budget_min: 320000,
	budget_max: 600000,
	currency: 'USD',
	location_pref: 0,
	published_at: null,
	poster: null,
	disciplines: [],
	tools: [],
	skills: [],
	applicant_count: 0,
};
const answers = (gigs: unknown[]) =>
	vi.fn(async (url: string) =>
		Response.json(
			url.startsWith('/api/gigs')
				? { gigs, next_cursor: null }
				: url.startsWith('/api/talent')
					? { talent: [], next_cursor: null }
					: { vertical_id: 1, taxonomy: [] },
		),
	);

beforeEach(() => queryClient.clear());
afterEach(() => {
	cleanup();
	vi.unstubAllGlobals();
});

it.each([
	['the home gigs', FeaturedGigs, 'No open gigs right now', '/post'],
	['the gig list', GigBrowser, 'No open gigs right now', '/post'],
	['the home talent', FeaturedTalent, 'No vetted talent listed yet', '/apply'],
	['the talent list', TalentBrowser, 'No vetted talent listed yet', '/apply'],
])('%s says so when the database holds none', async (_, List, title, href) => {
	vi.stubGlobal('fetch', answers([]));
	render(<List />);
	expect(await screen.findByText(title)).toBeTruthy();
	expect(screen.getByRole('link').getAttribute('href')).toBe(href);
});

it.each([
	['home', FeaturedGigs],
	['the gig list', GigBrowser],
])('%s shows the rows the API sends, in dollars and credits', async (_, List) => {
	vi.stubGlobal('fetch', answers([GIG]));
	render(<List />);
	expect(await screen.findByText('A database gig')).toBeTruthy();
	expect(screen.getByText('$3,200–$6,000')).toBeTruthy();
	expect(screen.getByText('3.2B–6B credits')).toBeTruthy();
});
