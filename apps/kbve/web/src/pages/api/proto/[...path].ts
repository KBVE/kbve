import type { APIRoute, GetStaticPaths } from 'astro';

import { allFiles, type ProtoFile } from '@/lib/proto-bundle';

export const getStaticPaths = (() =>
	allFiles().map((file) => ({
		params: { path: file.path },
		props: { file },
	}))) satisfies GetStaticPaths;

export const GET: APIRoute = ({ props }) =>
	new Response((props.file as ProtoFile).source, {
		headers: { 'Content-Type': 'text/plain; charset=utf-8' },
	});
