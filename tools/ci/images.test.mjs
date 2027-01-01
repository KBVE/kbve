import assert from 'node:assert/strict';
import { test } from 'node:test';

import { changedImages, findImages, imageRef, imagesForPhase, isPublished, parseImage, namedImages, readyRefs } from './images.mjs';

const toml = (image, more = '') => `version = "1.2.3"\nimage = "${image}"\n${more}`;
const find = (files) => findImages(Object.keys(files), (f) => files[f], () => true);

test('a version.toml is an image once it names one', () => {
    assert.equal(parseImage('crates/a', 'version = "0.1.0"\npublish = true\n'), undefined);
    assert.deepEqual(parseImage('services/a', toml('a')), { name: 'a', version: '1.2.3', folder: 'services/a', context: 'services/a' });
    assert.equal(parseImage('services/a', toml('a', 'context = "."\n')).context, '.');
});

test('an image names the LFS files it needs, and the others say nothing of it', () => {
    assert.equal(parseImage('apps/a', toml('a', 'lfs = "arpg"\n')).lfs, 'arpg');
    assert.ok(!('lfs' in parseImage('apps/a', toml('a'))));
    assert.throws(() => parseImage('apps/a', toml('a', 'lfs = "../b"\n')), /lfs/);
});

test('a name, version or context it cannot use is refused', () => {
    for (const bad of ['', 'A', 'a/b', 'a:1', 'a; rm']) assert.throws(() => parseImage('x', toml(bad)), /plain name/, bad);
    assert.throws(() => parseImage('x', 'version = "latest"\nimage = "a"\n'), /1\.2\.3/);
    assert.throws(() => parseImage('x', toml('a', 'context = "../b"\n')), /context/);
    assert.throws(() => parseImage('x', toml('a', 'publish_on = "pr"\n')), /publish_on/);
});

test('main images wait for a main build, but deployed refs must already exist', () => {
    const dev = parseImage('apps/a', toml('a'));
    const main = parseImage('apps/b', toml('b', 'publish_on = "main"\n'));
    assert.deepEqual(imagesForPhase([dev, main], 'dev'), [dev]);
    assert.deepEqual(imagesForPhase([dev, main], 'main'), [main]);
    assert.deepEqual(readyRefs([dev, main], []), [imageRef(dev)]);
    assert.deepEqual(readyRefs([dev, main], [imageRef(main)]), [imageRef(dev), imageRef(main)]);
});

test('two folders cannot be one image, and each needs a Dockerfile', () => {
    assert.throws(() => find({ 'a/version.toml': toml('x'), 'b/version.toml': toml('x') }), /both the image x/);
    assert.throws(() => findImages(['a/version.toml'], () => toml('x'), () => false), /no Dockerfile/);
});

test('a change builds its own image, and a change to the builder tries one', () => {
    const images = find({ 'services/a/version.toml': toml('a'), 'services/ab/version.toml': toml('ab') });
    const names = (...changed) => changedImages(images, changed).map((i) => i.name);
    assert.deepEqual(names('services/ab/Dockerfile'), ['ab']);
    assert.deepEqual(names('README.md'), []);
    assert.deepEqual(names('tools/ci/build-image.sh'), ['a']);
    assert.deepEqual(names('tools/ci/build-image.sh', 'services/ab/Dockerfile'), ['ab']);
});

test('only a clear no counts as not published', () => {
    assert.equal(isPublished('r', () => ({ status: 0, output: '{}' })), true);
    assert.equal(isPublished('r', () => ({ status: 1, output: 'manifest unknown' })), false);
    const waits = [];
    assert.throws(() => isPublished('r', () => ({ status: 1, output: 'denied' }), (s) => waits.push(s)), /cannot tell/);
    assert.deepEqual(waits, [5, 20]);
    const answers = [{ status: 1, output: 'context deadline exceeded' }, { status: 0, output: '{}' }];
    assert.equal(isPublished('r', () => answers.shift(), () => {}), true);
});

test("a rebuild of someone else's release keeps its number", () => {
    const at = (version) => parseImage('a', `version = "${version}"\nimage = "a"\n`).version;
    assert.equal(at('17.12.0.001-2'), '17.12.0.001-2');
    for (const bad of ['17.12', '1.2.3-', '1.2.3.4.5', '1.2.3-rc1']) assert.throws(() => at(bad), /1\.2\.3/);
});

test('a generated Cargo stub builds no image', () => {
    const images = [{ name: 'a', folder: 'apps/a' }];
    assert.deepEqual(changedImages(images, ['apps/a/Cargo.workspace.toml', 'Cargo.lock']), []);
    assert.deepEqual(changedImages(images, ['apps/a/Dockerfile']), images);
});

test('only the images of this registry that manifests run are looked for', () => {
    const ours = 'ghcr.io/kbve/kbve';
    assert.deepEqual(
        namedImages([
            `      - image: ${ours}/b:1.0.0\n        image: '${ours}/a:0.1.0'\n`,
            `    imageName: ${ours}/db:17.12.0.001-2\n# image: ${ours}/off:1.0.0\n`,
            `image: nginx:1\nimage: ghcr.io/other/kbve/x:1.0.0\nimage: ${ours}/b:1.0.0\n`,
        ]),
        [`${ours}/a:0.1.0`, `${ours}/b:1.0.0`, `${ours}/db:17.12.0.001-2`],
    );
});
