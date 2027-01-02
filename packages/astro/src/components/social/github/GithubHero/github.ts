export interface Contributor {
	id: number;
	login: string;
	avatar_url: string;
	html_url: string;
	contributions: number;
}

const GITHUB_API_URL = 'https://api.github.com/repos/kbve/kbve/contributors';
const EXCLUDED_USERS = ['actions-user', 'github-actions[bot]'];
const FETCH_COUNT = 50;

let contributors: Promise<Contributor[] | null> | undefined;

async function fetchContributors(): Promise<Contributor[] | null> {
	const token = process.env.GITHUB_TOKEN;
	try {
		const response = await fetch(`${GITHUB_API_URL}?per_page=${FETCH_COUNT}`, {
			headers: {
				Accept: 'application/vnd.github.v3+json',
				...(token ? { Authorization: `Bearer ${token}` } : {}),
			},
			signal: AbortSignal.timeout(10_000),
		});
		if (!response.ok) {
			throw new Error(`GitHub API error: ${response.status}`);
		}
		const all: Contributor[] = await response.json();
		return all.filter((c) => !EXCLUDED_USERS.includes(c.login));
	} catch (err) {
		const reason = err instanceof Error ? err.message : String(err);
		console.warn(`GithubHero: contributors unavailable (${reason}); rendering without them`);
		return null;
	}
}

export async function getContributors(limit: number): Promise<Contributor[] | null> {
	contributors ??= fetchContributors();
	const all = await contributors;
	return all ? all.slice(0, limit) : null;
}
