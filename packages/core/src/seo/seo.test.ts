import { describe, expect, it } from 'vitest';
import { buildSeo } from './meta';
import {
	breadcrumbList,
	graph,
	itemList,
	jobPosting,
	organization,
	person,
	website,
} from './schema';

const base = { title: 'T', description: 'D', url: 'https://x.test/p' };

const find = (meta: { name?: string; property?: string; content: string }[], key: string) =>
	meta.find((m) => m.name === key || m.property === key)?.content;

describe('buildSeo', () => {
	it('defaults to website type and summary card without an image', () => {
		const r = buildSeo(base);
		expect(r).toMatchObject({ title: 'T', canonical: base.url });
		expect(find(r.meta, 'og:type')).toBe('website');
		expect(find(r.meta, 'twitter:card')).toBe('summary');
		expect(find(r.meta, 'og:image')).toBeUndefined();
		expect(find(r.meta, 'robots')).toBeUndefined();
	});

	it('an image upgrades the card and adds both image tags', () => {
		const r = buildSeo({ ...base, image: 'https://x.test/i.png' });
		expect(find(r.meta, 'twitter:card')).toBe('summary_large_image');
		expect(find(r.meta, 'og:image')).toBe('https://x.test/i.png');
		expect(find(r.meta, 'twitter:image')).toBe('https://x.test/i.png');
	});

	it('an explicit card wins over the image default', () => {
		const r = buildSeo({ ...base, image: 'i', twitterCard: 'summary' });
		expect(find(r.meta, 'twitter:card')).toBe('summary');
	});

	it('emits optional site, twitter handle and noindex', () => {
		const r = buildSeo({
			...base,
			siteName: 'S',
			twitterSite: '@s',
			noindex: true,
			type: 'article',
		});
		expect(find(r.meta, 'og:site_name')).toBe('S');
		expect(find(r.meta, 'twitter:site')).toBe('@s');
		expect(find(r.meta, 'robots')).toBe('noindex');
		expect(find(r.meta, 'og:type')).toBe('article');
	});
});

describe('schema builders', () => {
	it('organization omits empty optionals', () => {
		const o = organization({ id: '#o', name: 'N', url: 'u', sameAs: [] });
		expect(o).toEqual({ '@type': 'Organization', '@id': '#o', name: 'N', url: 'u' });
		expect(organization({ id: '#o', name: 'N', url: 'u', sameAs: ['a'] }).sameAs).toEqual(['a']);
	});

	it('website wraps publisher as a reference', () => {
		expect(website({ id: 'w', name: 'n', url: 'u', publisher: 'p' }).publisher).toEqual({
			'@id': 'p',
		});
	});

	it('breadcrumbList and itemList are 1-indexed', () => {
		const b = breadcrumbList([['A', '/a'], ['B', '/b']]) as any;
		expect(b.itemListElement.map((e: any) => e.position)).toEqual([1, 2]);
		expect(b.itemListElement[1]).toMatchObject({ name: 'B', item: '/b' });
		const l = itemList([{ name: 'A', url: '/a' }]) as any;
		expect(l.itemListElement[0]).toMatchObject({ position: 1, url: '/a' });
	});

	it('person has no @id unless given', () => {
		expect('@id' in person({ name: 'P' })).toBe(false);
		expect(person({ name: 'P', id: 'x' })['@id']).toBe('x');
	});

	describe('jobPosting', () => {
		const job = { title: 't', description: 'd', url: 'u' };

		it('salary needs both a min and a currency', () => {
			expect('baseSalary' in jobPosting({ ...job, salaryMin: 1 })).toBe(false);
			expect('baseSalary' in jobPosting({ ...job, currency: 'USD' })).toBe(false);
		});

		it('salaryMin of zero is still disclosed', () => {
			const j = jobPosting({ ...job, salaryMin: 0, currency: 'USD' }) as any;
			expect(j.baseSalary.value.minValue).toBe(0);
			expect('maxValue' in j.baseSalary.value).toBe(false);
		});

		it('includes maxValue when given', () => {
			const j = jobPosting({ ...job, salaryMin: 1, salaryMax: 2, currency: 'USD' }) as any;
			expect(j.baseSalary.value).toMatchObject({ minValue: 1, maxValue: 2 });
		});

		it('remote takes precedence over a location', () => {
			const j = jobPosting({ ...job, remote: true, location: 'NYC' });
			expect(j.jobLocationType).toBe('TELECOMMUTE');
			expect('jobLocation' in j).toBe(false);
			const onsite = jobPosting({ ...job, location: 'NYC' }) as any;
			expect(onsite.jobLocation.address).toBe('NYC');
		});

		it('maps hiring organization url to sameAs', () => {
			const j = jobPosting({ ...job, hiringOrganization: { name: 'O', url: 'ou' } }) as any;
			expect(j.hiringOrganization).toMatchObject({ name: 'O', sameAs: 'ou' });
		});
	});

	describe('graph', () => {
		it('dedupes by @id, keeping the first, and keeps id-less nodes', () => {
			const g = graph([
				{ '@id': 'a', n: 1 },
				{ '@id': 'a', n: 2 },
				{ n: 3 },
				{ n: 4 },
			]) as any;
			expect(g['@context']).toBe('https://schema.org');
			expect(g['@graph']).toEqual([{ '@id': 'a', n: 1 }, { n: 3 }, { n: 4 }]);
		});
	});
});
