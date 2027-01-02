import { JSDOM } from 'jsdom';

const YOUTUBE_URL_REGEX = /https?:\/\/(www\.)?(youtube\.com|youtu\.be)\/[^\s]+/;

export async function fetchYoutubeTitle(url: string): Promise<string | null> {
	if (!YOUTUBE_URL_REGEX.test(url)) {
		console.error('Invalid YouTube URL');
		return null;
	}

	try {
		const response = await fetch(url);
		if (!response.ok)
			throw new Error(`HTTP error! status: ${response.status}`);
		const html = await response.text();
		const dom = new JSDOM(html);

		const videoElement = dom.window.document.querySelector(
			'meta[property="og:video:url"]',
		);

		if (!videoElement) {
			console.error('No valid video found on the page');
			return null;
		}

		const titleElement =
			dom.window.document.querySelector('meta[name="title"]') ||
			dom.window.document.querySelector('meta[property="og:title"]') ||
			dom.window.document.querySelector('title');

		if (titleElement) {
			return (
				titleElement.getAttribute('content') || titleElement.textContent
			);
		}
		return null;
	} catch (error) {
		console.error('Error fetching YouTube title:', error);
		return null;
	}
}

export function extractYoutubeLink(message: string): string | null {
	const urlMatches = message.match(
		/https?:\/\/(www\.)?(youtube\.com|youtu\.be)\/[^\s]+/g,
	);
	return urlMatches ? urlMatches[0] : null;
}

export function extractYoutubeId(message: string): string | null {
	const url = extractYoutubeLink(message);
	if (!url) {
		return null;
	}

	const videoIdMatch = url.match(/(?:v=|\/)([0-9A-Za-z_-]{11})(?:[?&]|$)/);
	return videoIdMatch ? videoIdMatch[1] : null;
}
