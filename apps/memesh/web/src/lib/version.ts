import versionToml from '../../../version.toml?raw';

// version.toml is what version-sync bumps and what the deployed image is tagged
// with, so the site reports it rather than package.json. Inlined by vite at
// build time; nothing reads the file at runtime.
export const version: string = versionToml.match(/^\s*version\s*=\s*"(.+?)"/m)![1];
