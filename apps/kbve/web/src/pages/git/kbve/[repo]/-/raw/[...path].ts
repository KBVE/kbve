import type { APIRoute, GetStaticPaths } from 'astro';

import {
	type MirrorFile,
	type MirrorRepo,
	mirrorRepos,
	mirrorSource,
} from '@/lib/git-mirror';

export const getStaticPaths = (() =>
	mirrorRepos().flatMap((repo) =>
		repo.files.map((file) => ({
			params: { repo: repo.repo, path: file.path },
			props: { repo, file },
		})),
	)) satisfies GetStaticPaths;

export const GET: APIRoute = ({ props }) => {
	const { repo, file } = props as { repo: MirrorRepo; file: MirrorFile };
	return new Response(mirrorSource(repo, file), {
		headers: { 'content-type': 'text/plain; charset=utf-8' },
	});
};
