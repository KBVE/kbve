import versionToml from '../../../version.toml?raw';

export const version: string = versionToml.match(
	/^\s*version\s*=\s*"(.+?)"/m,
)![1];
