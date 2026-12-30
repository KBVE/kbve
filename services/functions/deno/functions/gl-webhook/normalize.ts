// GitLab Issue Hook / Note Hook bodies turned into gh.upsert_issue params and a
// GitHub-shaped event payload, so the discord.sh worker reads both forges alike.

interface GitlabUser {
  username?: string;
}

interface GitlabIssueAttrs {
  iid?: number;
  title?: string;
  description?: string | null;
  state?: string;
  url?: string;
  confidential?: boolean;
  created_at?: string;
  updated_at?: string;
  closed_at?: string | null;
  action?: string;
  labels?: { title?: string; color?: string }[];
}

export interface GitlabPayload {
  object_kind?: string;
  event_type?: string;
  user?: GitlabUser;
  project?: { path_with_namespace?: string };
  object_attributes?: GitlabIssueAttrs & {
    id?: number;
    note?: string;
    noteable_type?: string;
    confidential?: boolean;
    internal?: boolean;
  };
  issue?: GitlabIssueAttrs;
  labels?: { title?: string; color?: string }[];
  assignees?: GitlabUser[];
  changes?: Record<string, unknown>;
}

export interface Normalized {
  owner: string;
  repo: string;
  eventType: string;
  actor: string | null;
  issue: {
    p_owner: string;
    p_repo: string;
    p_number: number;
    p_title: string;
    p_state: string;
    p_body: string | null;
    p_labels: { name?: string; color?: string }[];
    p_assignees: { login?: string }[];
    p_author: string | null;
    p_html_url: string;
    p_is_pull_request: boolean;
    p_github_node_id: string | null;
    p_github_created_at: string;
    p_github_updated_at: string;
    p_closed_at: string | null;
  };
  payload: Record<string, unknown>;
}

const ISSUE_ACTIONS: Record<string, string> = {
  open: "opened",
  close: "closed",
  reopen: "reopened",
};

function splitProject(path: string | undefined): { owner: string; repo: string } | null {
  if (!path) return null;
  const at = path.lastIndexOf("/");
  if (at <= 0 || at === path.length - 1) return null;
  const owner = path.slice(0, at);
  const repo = path.slice(at + 1);
  return owner.includes("/") ? null : { owner, repo };
}

function iso(ts: string | null | undefined): string | null {
  if (!ts) return null;
  const d = new Date(ts.replace(" UTC", "Z").replace(" ", "T"));
  return Number.isNaN(d.getTime()) ? null : d.toISOString();
}

export function normalize(event: string, p: GitlabPayload): Normalized | { skip: string } {
  if (event.startsWith("Confidential")) return { skip: "confidential" };
  if (event !== "Issue Hook" && event !== "Note Hook") return { skip: `event ${event}` };

  const proj = splitProject(p.project?.path_with_namespace);
  if (!proj) return { skip: "project path not owner/repo" };

  const isNote = event === "Note Hook";
  const attrs = isNote ? p.issue : p.object_attributes;
  if (isNote && p.object_attributes?.noteable_type !== "Issue") return { skip: "note not on an issue" };
  if (!attrs?.iid || !attrs.title || !attrs.url) return { skip: "no issue in payload" };
  if (attrs.confidential || (isNote && (p.object_attributes?.confidential || p.object_attributes?.internal))) {
    return { skip: "confidential" };
  }

  const created = iso(attrs.created_at);
  // A note bumps the issue's updated_at but carries none of its assignees, so it
  // writes as of the issue's creation: upsert_issue keeps the newer row it has.
  const updated = isNote ? created : iso(attrs.updated_at) ?? created;
  if (!created || !updated) return { skip: "no timestamps" };

  let eventType: string;
  if (isNote) {
    eventType = "commented";
  } else {
    const action = p.object_attributes?.action ?? "";
    if (action === "update") {
      const changes = p.changes ?? {};
      if ("title" in changes) eventType = "renamed";
      else if ("labels" in changes) eventType = "labeled";
      else if ("assignees" in changes) eventType = "assigned";
      else return { skip: "update the thread does not show" };
    } else {
      eventType = ISSUE_ACTIONS[action] ?? action;
    }
    if (!eventType) return { skip: "no action" };
  }

  const actor = p.user?.username ?? null;
  const labels = (p.labels ?? attrs.labels ?? []).map((l) => ({ name: l.title, color: l.color }));
  const payload: Record<string, unknown> = {
    source: "gitlab",
    action: isNote ? "created" : p.object_attributes?.action,
    sender: { login: actor },
  };
  if (isNote) {
    payload.comment = {
      id: p.object_attributes?.id,
      body: p.object_attributes?.note ?? "",
      user: { login: actor },
      html_url: p.object_attributes?.url,
    };
  }

  return {
    owner: proj.owner,
    repo: proj.repo,
    eventType,
    actor,
    issue: {
      p_owner: proj.owner,
      p_repo: proj.repo,
      p_number: attrs.iid,
      p_title: attrs.title,
      p_state: attrs.state === "closed" ? "closed" : "open",
      p_body: attrs.description ?? null,
      p_labels: labels,
      p_assignees: (p.assignees ?? []).map((a) => ({ login: a.username })),
      p_author: !isNote && p.object_attributes?.action === "open" ? actor : null,
      p_html_url: attrs.url,
      p_is_pull_request: false,
      p_github_node_id: null,
      p_github_created_at: created,
      p_github_updated_at: updated,
      p_closed_at: iso(attrs.closed_at),
    },
    payload,
  };
}
