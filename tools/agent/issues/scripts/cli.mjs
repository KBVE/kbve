import { accessSync, existsSync } from 'node:fs';
import { isAbsolute, resolve } from 'node:path';

export function parseArgs(argv) {
  const args = {};
  const booleanFlags = new Set(['allow-update', 'partial', 'acceptance-reviewed', 'check', 'install', 'uninstall']);
  for (let index = 0; index < argv.length; index += 1) {
    const value = argv[index];
    if (value === '--help' || value === '-h') args.help = true;
    else if (value.startsWith('--')) {
      const name = value.slice(2);
      if (booleanFlags.has(name)) {
        args[name] = true;
        continue;
      }
      if (!argv[index + 1] || argv[index + 1].startsWith('--')) throw new Error(`${value} requires a value`);
      args[name] = argv[++index];
    } else throw new Error(`unexpected argument: ${value}`);
  }
  return args;
}

export function findRepoRoot(start = process.cwd()) {
  let current = resolve(start);
  while (current !== resolve(current, '..')) {
    try {
      const marker = resolve(current, '.moon/workspace.yml');
      accessSync(marker);
      return current;
    } catch { current = resolve(current, '..'); }
  }
  throw new Error('could not locate repository root');
}

export function resolveInput(file, repoRoot) {
  if (isAbsolute(file)) return file;
  const currentPath = resolve(file);
  return existsSync(currentPath) ? currentPath : resolve(repoRoot, file);
}

export function fail(error) {
  process.stderr.write(`agent-issues: ${error.message}\n`);
  process.exitCode = error.exitCode ?? 1;
}
