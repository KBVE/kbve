// The container images this repo builds: every folder whose version.toml names an
// `image`. The Dockerfile sits beside it, and is given its own folder unless
// `context = "."` hands it the whole repo. `lfs = "arpg"` fetches that game's LFS files
// first, as tools/lfs/remotes.tsv lists them.
//
//   node tools/ci/images.mjs                   every image, as JSON
//   node tools/ci/images.mjs --changed <base>  those whose folder changed since <base>
//   node tools/ci/images.mjs --unpublished      unpublished dev images
//   node tools/ci/images.mjs --unpublished-main unpublished main images
//   node tools/ci/images.mjs --ready            fails unless every dev image, and every
//                                               one kube/ names, can be pulled from ghcr.io

import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const REGISTRY = 'ghcr.io/kbve/kbve';

// What builds and publishes an image. A change here tries one image, not all.
const MACHINERY = ['tools/ci/images.mjs', 'tools/ci/build-image.sh', '.github/workflows/images.yml'];

export function parseImage(folder, text) {
    const read = (key) => text.match(new RegExp(`^${key}\\s*=\\s*"([^"]*)"\\s*$`, 'm'))?.[1];
    if (!/^image\s*=/m.test(text)) return undefined;
    const name = read('image');
    const version = read('version');
    const context = read('context') ?? folder;
    if (!/^[a-z0-9]+(-[a-z0-9]+)*$/.test(name ?? '')) throw new Error(`${folder}: image must be a plain name like "chat-relay"`);
    // "17.12.0.001-2" is our second build of someone else's 17.12.0.001.
    if (!/^\d+(\.\d+){2,3}(-\d+)?$/.test(version ?? '')) throw new Error(`${folder}: version must look like "1.2.3"`);
    if (context !== folder && context !== '.') throw new Error(`${folder}: context can only be "."`);
    const lfs = read('lfs');
    if (lfs !== undefined && !/^[a-z0-9]+$/.test(lfs)) throw new Error(`${folder}: lfs must be a name from tools/lfs/remotes.tsv`);
    const publishOn = read('publish_on');
    if (publishOn !== undefined && !['dev', 'main'].includes(publishOn)) throw new Error(`${folder}: publish_on must be "dev" or "main"`);
    return { name, version, folder, context, ...(lfs && { lfs }), ...(publishOn && { publishOn }) };
}

export function findImages(files, read, exists) {
    const images = [];
    for (const file of files) {
        const image = parseImage(dirname(file), read(file));
        if (!image) continue;
        if (!exists(`${image.folder}/Dockerfile`)) throw new Error(`${image.folder}: no Dockerfile beside its version.toml`);
        const other = images.find((i) => i.name === image.name);
        if (other) throw new Error(`${other.folder} and ${image.folder} are both the image ${image.name}`);
        images.push(image);
    }
    return images;
}

export function changedImages(images, changed) {
    // A script writes the Cargo stubs whenever any crate joins the workspace.
    const real = changed.filter((f) => !f.endsWith('/Cargo.workspace.toml'));
    const own = images.filter((i) => real.some((f) => f.startsWith(`${i.folder}/`)));
    if (own.length || !changed.some((f) => MACHINERY.includes(f))) return own;
    return images.slice(0, 1);
}

const sleep = (seconds) => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, seconds * 1000);

// An answer that is neither yes nor no, after a few tries, stops the run rather
// than overwrite a version.
export function isPublished(ref, inspect, wait = sleep) {
    for (const seconds of [5, 20, 0]) {
        const { status, output } = inspect(ref);
        if (status === 0) return true;
        if (/manifest unknown|name unknown|not found/i.test(output)) return false;
        if (!seconds) throw new Error(`cannot tell whether ${ref} exists: ${output}`);
        wait(seconds);
    }
}

// The images of this registry that manifests run. A commented-out line runs nothing.
export function namedImages(texts) {
    const line = new RegExp(`^[^#\\n]*?\\b(?:image|imageName): *['"]?(${REGISTRY}/[^\\s'"]+)`, 'gm');
    return [...new Set(texts.flatMap((text) => [...text.matchAll(line)].map((m) => m[1])))].sort();
}

export const imageRef = (image) => `${REGISTRY}/${image.name}:${image.version}`;
export const imagesForPhase = (images, phase) => images.filter((image) => (image.publishOn ?? 'dev') === phase);
export const readyRefs = (images, named) => [...new Set([...imagesForPhase(images, 'dev').map(imageRef), ...named])];

function run() {
    const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
    const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 }).split('\n').filter(Boolean);
    const images = findImages(
        git('ls-files', '--', 'version.toml', '*/version.toml'),
        (f) => readFileSync(join(root, f), 'utf8'),
        (f) => existsSync(join(root, f)),
    );
    const [mode, base] = process.argv.slice(2);
    if (!mode) return images;
    if (mode === '--changed' && base) return changedImages(images, git('diff', '--name-only', `${base}...HEAD`));
    const inspect = (ref) => {
        const r = spawnSync('docker', ['manifest', 'inspect', ref], { encoding: 'utf8' });
        return { status: r.status, output: `${r.stdout}${r.stderr}` };
    };
    if (mode === '--unpublished' || mode === '--unpublished-main') {
        const phase = mode === '--unpublished-main' ? 'main' : 'dev';
        return imagesForPhase(images, phase).filter((image) => !isPublished(imageRef(image), inspect));
    }
    if (mode === '--ready') {
        const named = namedImages(git('ls-files', '--', 'kube/**.yaml', 'kube/**.yml').map((f) => readFileSync(join(root, f), 'utf8')));
        const refs = readyRefs(images, named);
        const missing = refs.filter((ref) => !isPublished(ref, inspect));
        if (missing.length) throw new Error(`not on ghcr.io yet: ${missing.join(', ')}`);
        return { ready: refs.length, namedByKube: named.length };
    }
    throw new Error('usage: images.mjs [--changed <base> | --unpublished | --unpublished-main | --ready]');
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) console.log(JSON.stringify(run()));
