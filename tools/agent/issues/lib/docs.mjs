import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { execFileSync } from 'node:child_process';

const topicAliases = { typescript: 'javascript', tsx: 'javascript', jsx: 'javascript', cpp: 'unreal' };

function titleFromSlug(slug) {
  const name = slug.split('/').at(-1).replace(/-crate$/, ' crate').replaceAll('-', ' ');
  return name.replace(/\b\w/g, (letter) => letter.toUpperCase());
}

export function loadDocs(repoRoot) {
  return JSON.parse(readFileSync(resolve(repoRoot, 'packages/data/graph/monorepo/docs.json'), 'utf8'));
}

export function loadProjects(repoRoot) {
  let projects;
  try {
    if (process.env.MOON_TASK_ID) throw new Error('do not recursively invoke Moon from a Moon task');
    const data = JSON.parse(execFileSync('moon', ['query', 'projects'], {
      cwd: repoRoot,
      encoding: 'utf8',
      maxBuffer: 32 * 1024 * 1024,
    }));
    projects = Object.fromEntries(data.projects.map((project) => [project.id, {
      data: { root: project.source, language: project.language },
    }]));
  } catch {
    const data = JSON.parse(readFileSync(resolve(repoRoot, 'packages/data/graph/monorepo/projects.json'), 'utf8'));
    projects = data.graph?.nodes ?? {};
  }
  // The committed graph is regenerated separately and may trail the project
  // currently introducing this tool. Keep self-validation available inside a
  // Moon task, where recursively invoking `moon query` is not supported.
  projects['agent-issues'] ??= { data: { root: 'tools/agent/issues', language: 'javascript' } };
  return projects;
}

export function resolveReferences(issue, docs, projects, { coordination = false } = {}) {
  const references = [];
  const warnings = [];
  const seen = new Set();
  const add = (kind, slug, title) => {
    const url = `${docs.site}/${slug.replace(/^\/+|\/+$/g, '')}/`;
    if (seen.has(url)) return;
    seen.add(url);
    references.push({ kind, slug, title, url });
  };

  for (const projectId of issue.scope.projects) {
    const project = projects[projectId];
    if (!project) {
      warnings.push(`unknown Moon project: ${projectId}`);
      continue;
    }
    const root = project.data?.root ?? project.source;
    const candidates = Object.keys(docs.dirs).filter((dir) => root === dir || root.startsWith(`${dir}/`));
    const best = candidates.sort((a, b) => b.length - a.length)[0];
    if (best) add('project', docs.dirs[best], titleFromSlug(docs.dirs[best]));
    else warnings.push(`no live documentation page for project: ${projectId}`);
    const language = topicAliases[project.data?.language] ?? project.data?.language;
    const topic = docs.topics?.[language];
    if (topic) add('language', topic, titleFromSlug(topic));
  }

  const pathTopics = [
    [/\.(?:ts|tsx|js|jsx|mjs|cjs)$/, 'javascript'], [/\.rs$|Cargo\.toml$/, 'rust'],
    [/\.py$|pyproject\.toml$/, 'python'], [/Dockerfile|docker\//i, 'docker'],
    [/\.sql$/, 'sql'], [/\.uproject$|packages\/unreal\//, 'unreal'], [/\.godot$|godot/i, 'godot'],
  ];
  for (const path of issue.scope.paths) {
    for (const [pattern, topicName] of pathTopics) {
      if (pattern.test(path) && docs.topics?.[topicName]) add('language', docs.topics[topicName], titleFromSlug(docs.topics[topicName]));
    }
  }
  if (coordination || issue.scope.projects.length > 1) add('coordination', 'graph', 'KBVE project graph');
  return { references, warnings };
}
