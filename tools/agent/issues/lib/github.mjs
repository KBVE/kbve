import { execFileSync } from 'node:child_process';

export class GitHubError extends Error {
  constructor(message, { authorization = false } = {}) {
    super(message);
    this.exitCode = authorization ? 2 : 4;
  }
}

export function execGh(args, { input } = {}) {
  try {
    return execFileSync('gh', args, {
      encoding: 'utf8',
      input,
      maxBuffer: 16 * 1024 * 1024,
      stdio: ['pipe', 'pipe', 'pipe'],
    }).trim();
  } catch (error) {
    const detail = error.stderr?.trim() || error.message;
    const authorization = error.status === 4 || /(?:HTTP 40[13]|auth|permission|scope)/i.test(detail);
    throw new GitHubError(`gh ${args[0]} failed: ${detail}`, { authorization });
  }
}

function parseProject(value) {
  if (value === null) return null;
  const match = /^([A-Za-z0-9-]+)\/(\d+)$/.exec(value);
  if (!match) throw new Error(`invalid project destination: ${value}`);
  return { owner: match[1], number: Number(match[2]) };
}

export class GhIssueStore {
  constructor({ repository = 'KBVE/kbve', project = 'kbve/5', run = execGh } = {}) {
    this.repository = repository;
    this.project = parseProject(project);
    this.run = run;
  }

  async getIssue(number) {
    const fields = ['number', 'url', 'title', 'body', 'state', 'parent', 'blockedBy', 'blocking', 'subIssues', 'projectItems', 'closedByPullRequestsReferences'];
    return JSON.parse(this.run(['issue', 'view', String(number), '--repo', this.repository, '--json', fields.join(',')]));
  }

  async preflight({ labels = [], assignees = [] } = {}) {
    const auth = JSON.parse(this.run(['auth', 'status', '--active', '--hostname', 'github.com', '--json', 'hosts']));
    const active = auth.hosts?.['github.com']?.find((account) => account.active && account.state === 'success');
    if (!active) throw new GitHubError('no active authenticated GitHub account', { authorization: true });
    const scopes = new Set((active.scopes ?? '').split(',').map((scope) => scope.trim()).filter(Boolean));
    if (this.project && !scopes.has('project')) {
      throw new GitHubError('GitHub token requires the project scope before issue publication', { authorization: true });
    }
    const available = new Set(JSON.parse(this.run([
      'label', 'list', '--repo', this.repository, '--limit', '1000', '--json', 'name',
    ])).map((label) => label.name));
    const missing = [...new Set(labels)].filter((label) => !available.has(label));
    if (missing.length) throw new Error(`repository labels do not exist: ${missing.join(', ')}`);
    for (const assignee of [...new Set(assignees)]) {
      this.run(['api', `/repos/${this.repository}/assignees/${assignee}`]);
    }
    if (this.project) this.run(['project', 'view', String(this.project.number), '--owner', this.project.owner, '--format', 'json']);
  }

  async findByIdentity(planId, key) {
    const query = `repo:${this.repository} in:body \"plan: ${planId}\" \"key: ${key}\"`;
    const result = JSON.parse(this.run(['api', '--method', 'GET', '--paginate', '--slurp', '/search/issues', '-f', `q=${query}`, '-f', 'per_page=100']));
    const items = Array.isArray(result) ? result.flatMap((page) => page.items ?? []) : result.items;
    return items.filter((issue) => issue.body?.replaceAll('\r\n', '\n').includes(`plan: ${planId}\nkey: ${key}\n`)).map((issue) => ({
      id: issue.id, number: issue.number, url: issue.html_url, title: issue.title, body: issue.body, state: issue.state,
    }));
  }

  async create(issue, { labels = [], assignees = [], parent } = {}) {
    const args = ['issue', 'create', '--repo', this.repository, '--title', issue.title, '--body-file', '-'];
    for (const label of labels) args.push('--label', label);
    for (const assignee of assignees) args.push('--assignee', assignee);
    if (parent) args.push('--parent', String(parent.number));
    const url = this.run(args, { input: issue.body }).split(/\r?\n/).at(-1);
    const number = Number(url.match(/\/issues\/(\d+)\/?$/)?.[1]);
    if (!number) throw new GitHubError(`could not parse created issue URL: ${url}`);
    return { number, url };
  }

  async update(existing, issue, { labels = [], assignees = [] } = {}) {
    const args = ['issue', 'edit', String(existing.number), '--repo', this.repository, '--title', issue.title, '--body-file', '-'];
    for (const label of labels) args.push('--add-label', label);
    for (const assignee of assignees) args.push('--add-assignee', assignee);
    this.run(args, { input: issue.body });
    return existing;
  }

  async ensureProject(issue) {
    if (this.project) this.run(['project', 'item-add', String(this.project.number), '--owner', this.project.owner, '--url', issue.url]);
  }

  async ensureParent(parent, child) {
    const children = JSON.parse(this.run(['api', '--method', 'GET', `/repos/${this.repository}/issues/${parent.number}/sub_issues`, '-f', 'per_page=100']));
    if (children.some((issue) => issue.number === child.number)) return;
    let childId = child.id;
    if (!childId) childId = JSON.parse(this.run(['api', `/repos/${this.repository}/issues/${child.number}`])).id;
    this.run(['api', '--method', 'POST', `/repos/${this.repository}/issues/${parent.number}/sub_issues`, '-F', `sub_issue_id=${childId}`]);
  }
}
