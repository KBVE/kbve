import { assertEquals } from "https://deno.land/std@0.168.0/testing/asserts.ts";
import { normalize, type GitlabPayload } from "./normalize.ts";

const issue = {
  iid: 157,
  title: "discordsh: gitlab issues sync",
  description: "body",
  state: "opened",
  url: "https://gitlab.com/kbve/workspace/-/issues/157",
  created_at: "2026-11-26 21:00:00 UTC",
  updated_at: "2026-11-28 10:00:00 UTC",
  closed_at: null,
};
const project = { path_with_namespace: "kbve/workspace" };

Deno.test("an opened issue becomes an opened event with its author", () => {
  const n = normalize("Issue Hook", {
    object_kind: "issue",
    user: { username: "h0lybyte" },
    project,
    object_attributes: { ...issue, action: "open" },
    labels: [{ title: "type::feature", color: "#00f" }],
    assignees: [{ username: "h0lybyte" }],
  });
  if ("skip" in n) throw new Error(n.skip);
  assertEquals([n.owner, n.repo, n.eventType, n.actor], ["kbve", "workspace", "opened", "h0lybyte"]);
  assertEquals(n.issue.p_state, "open");
  assertEquals(n.issue.p_author, "h0lybyte");
  assertEquals(n.issue.p_labels, [{ name: "type::feature", color: "#00f" }]);
  assertEquals(n.issue.p_github_updated_at, "2026-11-28T10:00:00.000Z");
});

Deno.test("close and reopen map to the github action names", () => {
  for (const [action, want] of [["close", "closed"], ["reopen", "reopened"]]) {
    const n = normalize("Issue Hook", { project, user: {}, object_attributes: { ...issue, action } });
    if ("skip" in n) throw new Error(n.skip);
    assertEquals(n.eventType, want);
  }
});

Deno.test("updates post only what the thread shows", () => {
  const upd = (changes: Record<string, unknown>) =>
    normalize("Issue Hook", { project, object_attributes: { ...issue, action: "update" }, changes });
  for (const [key, want] of [["title", "renamed"], ["labels", "labeled"], ["assignees", "assigned"]]) {
    const n = upd({ [key]: {} });
    if ("skip" in n) throw new Error(n.skip);
    assertEquals(n.eventType, want);
  }
  assertEquals(upd({ description: {} }), { skip: "update the thread does not show" });
  assertEquals(upd({}), { skip: "update the thread does not show" });
});

Deno.test("a note carries a github-shaped comment and does not rewrite the issue", () => {
  const p: GitlabPayload = {
    object_kind: "note",
    user: { username: "agent-reviewer" },
    project,
    object_attributes: { id: 4336307986, note: "looks good", noteable_type: "Issue", url: "u" },
    issue,
  };
  const n = normalize("Note Hook", p);
  if ("skip" in n) throw new Error(n.skip);
  assertEquals(n.eventType, "commented");
  assertEquals(n.payload.comment, { id: 4336307986, body: "looks good", user: { login: "agent-reviewer" }, html_url: "u" });
  assertEquals(n.issue.p_github_updated_at, n.issue.p_github_created_at);
  assertEquals(n.issue.p_author, null);
});

Deno.test("confidential issues and notes never pass", () => {
  assertEquals(normalize("Confidential Issue Hook", { project }), { skip: "confidential" });
  assertEquals(normalize("Confidential Note Hook", { project }), { skip: "confidential" });
  assertEquals(
    normalize("Issue Hook", { project, object_attributes: { ...issue, action: "open", confidential: true } }),
    { skip: "confidential" },
  );
  assertEquals(
    normalize("Note Hook", {
      project,
      issue,
      object_attributes: { id: 1, note: "x", noteable_type: "Issue", internal: true },
    }),
    { skip: "confidential" },
  );
});

Deno.test("merge request notes, subgroups and other events are skipped", () => {
  assertEquals(
    normalize("Note Hook", { project, issue, object_attributes: { id: 1, noteable_type: "MergeRequest" } }),
    { skip: "note not on an issue" },
  );
  assertEquals(
    normalize("Issue Hook", { project: { path_with_namespace: "a/b/c" }, object_attributes: issue }),
    { skip: "project path not owner/repo" },
  );
  assertEquals(normalize("Push Hook", { project }), { skip: "event Push Hook" });
});
