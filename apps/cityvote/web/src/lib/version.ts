import versionToml from '../../../server/version.toml?raw';

// version.toml is what version-sync bumps and what the image is tagged with.
export const version: string = versionToml.match(/^\s*version\s*=\s*"(.+?)"/m)![1];
