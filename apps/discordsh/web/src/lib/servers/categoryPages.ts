import { CATEGORIES } from './types';

/** What a category's own page says above its servers. */
export interface CategoryPage {
	id: string;
	label: string;
	heading: string;
	description: string;
	intro: string;
}

const COPY: Record<string, { heading: string; intro: string }> = {
	gaming: {
		heading: 'Gaming Discord servers',
		intro: 'Squads, clans, speedrunners and modding communities: Discord servers for every game, from big competitive titles to the indie you cannot stop playing. Find a group to queue with, or a server built around the one game you care about.',
	},
	anime: {
		heading: 'Anime & manga Discord servers',
		intro: 'Watch parties, seasonal threads, manga clubs and fan art: Discord servers for people who want to talk about the episode the moment it ends.',
	},
	music: {
		heading: 'Music Discord servers',
		intro: 'Producers sharing stems, listening parties, genre communities and bands talking to their fans: Discord servers where music is the reason people show up.',
	},
	tech: {
		heading: 'Technology Discord servers',
		intro: 'Homelabs, hardware, Linux, self-hosting and the latest releases: Discord servers for people who take things apart to see how they work.',
	},
	art: {
		heading: 'Art & creative Discord servers',
		intro: 'Artists, writers, designers and makers sharing work in progress, running challenges and trading feedback: Discord servers for making things.',
	},
	education: {
		heading: 'Education Discord servers',
		intro: 'Study groups, language exchanges, tutoring and courses that keep going after class: Discord servers for learning something with other people.',
	},
	social: {
		heading: 'Social Discord servers',
		intro: 'Hangouts, chat communities and servers for meeting new people: Discord servers where the conversation is the point.',
	},
	programming: {
		heading: 'Programming Discord servers',
		intro: 'Help channels, code review, open-source projects and language communities: Discord servers for people who write software, from their first script to production.',
	},
	memes: {
		heading: 'Memes & humor Discord servers',
		intro: 'Shitposting, meme templates and the funniest people you have not met yet: Discord servers that exist to make you laugh.',
	},
	crypto: {
		heading: 'Crypto & finance Discord servers',
		intro: 'Markets, trading, investing and blockchain projects: Discord servers for talking money. Nothing here is financial advice.',
	},
	roleplay: {
		heading: 'Roleplay Discord servers',
		intro: 'Tabletop campaigns, persistent worlds, character bots and story-driven communities: Discord servers for playing someone else for a while.',
	},
};

/** NSFW has no page of its own: it stays out of search. */
export const CATEGORY_PAGES: CategoryPage[] = CATEGORIES.flatMap((c) => {
	const copy = COPY[c.id];
	if (!copy) return [];
	return [
		{
			id: c.id,
			label: c.label,
			heading: copy.heading,
			description: `${copy.heading}, ranked by votes on Discord.sh. ${copy.intro.split(':')[0]}.`,
			intro: copy.intro,
		},
	];
});

export function categoryHref(id: string): string {
	return CATEGORY_PAGES.some((c) => c.id === id)
		? `/c/${id}/`
		: `/?category=${id}#directory`;
}
