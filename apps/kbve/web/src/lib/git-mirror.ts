import { readFileSync } from 'node:fs';
import { join } from 'node:path';

export interface MirrorChange {
	sha: string;
	date: string;
}

export interface MirrorFile {
	path: string;
	size: number;
	changed?: MirrorChange | null;
}

export interface MirrorSnapshot extends MirrorChange {
	upstream: string | null;
	added: number;
	modified: number;
	deleted: number;
}

// history, archive and changed arrived after the first published index; a
// build reading an older one still renders, without them.
export interface MirrorRepo {
	repo: string;
	path: string;
	description: string;
	license: string | null;
	head: string;
	date: string;
	upstream: string | null;
	archive?: string;
	history?: MirrorSnapshot[];
	files: MirrorFile[];
}

export const NAMESPACE = 'kbve';

// Pages come only from the tree the git-mirror stage published, never from the
// checkout, so they show what a clone gets. A build without it has no pages.
const root = () => process.env.GIT_MIRROR_FILES;

let repos: MirrorRepo[] | undefined;

export function mirrorRepos(): MirrorRepo[] {
	const dir = root();
	if (!dir) return [];
	repos ??= JSON.parse(
		readFileSync(join(dir, NAMESPACE, 'index.json'), 'utf8'),
	);
	return repos!;
}

export function mirrorSource(repo: MirrorRepo, file: MirrorFile): string {
	return readFileSync(join(root()!, NAMESPACE, repo.repo, file.path), 'utf8');
}

export const cloneUrl = (repo: MirrorRepo) =>
	`https://kbve.com/git/${NAMESPACE}/${repo.repo}.git`;

export const repoHref = (repo: MirrorRepo) => `/git/${NAMESPACE}/${repo.repo}/`;

export const fileHref = (repo: MirrorRepo, file: MirrorFile) =>
	`${repoHref(repo)}${file.path}/`;

// `-` cannot be a published folder name a reader would expect, so raw files
// never shadow a page path.
export const rawHref = (repo: MirrorRepo, file: MirrorFile) =>
	`${repoHref(repo)}-/raw/${file.path}`;

export function publicCodeRepository(
	srcPath: string,
	list: MirrorRepo[],
): string | undefined {
	const repo = list.find(
		(r) => srcPath === r.path || srcPath.startsWith(`${r.path}/`),
	);
	if (!repo) return undefined;
	const rest = srcPath.slice(repo.path.length + 1);
	const file = repo.files.find((f) => f.path === rest);
	return `https://kbve.com${file ? fileHref(repo, file) : repoHref(repo)}`;
}

export const archiveHref =(repo: MirrorRepo) =>
	repo.archive ? `/git/${NAMESPACE}/${repo.archive}` : null;

export const graphHref = (repo: MirrorRepo) => `${repoHref(repo)}-/graph/`;

export const historyHref = (repo: MirrorRepo) => `${repoHref(repo)}-/history/`;

export const shortSha = (sha: string) => sha.slice(0, 9);

export const day = (iso: string) => iso.slice(0, 10);

export const dirId = (dir: string) => `d-${dir.replaceAll('/', '-')}`;

// /api/proto is the canonical address for a versioned schema; link it rather
// than a second copy.
export const apiHref = (repo: MirrorRepo, file: MirrorFile) =>
	repo.repo === 'proto' && /^kbve\/[^/]+\/v\d+\/[^/]+\.proto$/.test(file.path)
		? `/api/proto/${file.path}`
		: null;

export const formatSize = (n: number) =>
	n < 1024 ? `${n} B` : `${(n / 1024).toFixed(1)} KB`;

export interface MirrorDir {
	name: string;
	path: string;
	dirs: MirrorDir[];
	files: MirrorFile[];
	count: number;
	// Every folder a compacted row stands for, so a breadcrumb into any of
	// them still has an anchor to land on.
	paths: string[];
}

// Folders holding only one folder (`item/v1/`) show as one row; most schemas
// sit one version folder deep and the tree would otherwise double in height.
function compact(dir: MirrorDir): MirrorDir {
	dir.dirs = dir.dirs.map((sub) => {
		while (sub.dirs.length === 1 && sub.files.length === 0) {
			const only = sub.dirs[0];
			sub = {
				...only,
				name: `${sub.name}/${only.name}`,
				paths: [...sub.paths, ...only.paths],
			};
		}
		return compact(sub);
	});
	return dir;
}

export function mirrorTree(repo: MirrorRepo): MirrorDir {
	const root: MirrorDir = {
		name: '',
		path: '',
		dirs: [],
		files: [],
		count: 0,
		paths: [],
	};
	for (const file of repo.files) {
		const parts = file.path.split('/');
		let dir = root;
		dir.count++;
		for (const name of parts.slice(0, -1)) {
			const path = dir.path ? `${dir.path}/${name}` : name;
			let next = dir.dirs.find((d) => d.name === name);
			if (!next) {
				next = { name, path, dirs: [], files: [], count: 0, paths: [path] };
				dir.dirs.push(next);
			}
			next.count++;
			dir = next;
		}
		dir.files.push(file);
	}
	const sort = (dir: MirrorDir) => {
		dir.dirs.sort((a, b) => a.name.localeCompare(b.name));
		dir.files.sort((a, b) => a.path.localeCompare(b.path));
		dir.dirs.forEach(sort);
	};
	sort(root);
	return compact(root);
}

// Files in the order the tree shows them, for previous/next links.
export function treeOrder(dir: MirrorDir): MirrorFile[] {
	return [...dir.dirs.flatMap(treeOrder), ...dir.files];
}

const LANGS: Record<string, string> = {
	proto: 'proto',
	yaml: 'yaml',
	yml: 'yaml',
	md: 'md',
	json: 'json',
	toml: 'toml',
};

export const fileLang = (file: MirrorFile) =>
	LANGS[file.path.split('.').pop() ?? ''] ?? 'txt';
