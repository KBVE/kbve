import { defineRouteMiddleware } from '@astrojs/starlight/route-data';

const SUFFIX = ' | Discord.sh';

/** Starlight gives docs pages a bare og:title and no twitter title or description. */
export const onRequest = defineRouteMiddleware((context) => {
	const route = context.locals.starlightRoute;
	const title = route.entry.data.title.endsWith(SUFFIX)
		? route.entry.data.title
		: `${route.entry.data.title}${SUFFIX}`;
	const description = route.entry.data.description;

	for (const entry of route.head) {
		if (entry.tag === 'meta' && entry.attrs?.property === 'og:title') {
			entry.attrs.content = title;
		}
	}
	route.head.push({
		tag: 'meta',
		attrs: { name: 'twitter:title', content: title },
	});
	if (description) {
		route.head.push({
			tag: 'meta',
			attrs: { name: 'twitter:description', content: description },
		});
	}
});
