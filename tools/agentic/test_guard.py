import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guard  # noqa: E402

ALLOWED = ("apps/kbve/src/**",)
OK = "apps/kbve/src/lib/view.ts"


def change(path, added=("x = 1",), removed=(), mode=None):
    head = [f"diff --git a/{path} b/{path}"]
    if mode:
        head.append(mode)
    head += [
        "index 1111111..2222222 100644",
        f"--- a/{path}",
        f"+++ b/{path}",
        f"@@ -1,{len(removed)} +1,{len(added)} @@",
    ]
    lines = head + [f"-{x}" for x in removed] + [f"+{x}" for x in added]
    return "\n".join(lines) + "\n"


def judge(diff, allowed=ALLOWED):
    return guard.findings(diff, allowed)


class Paths(unittest.TestCase):
    def test_a_change_inside_the_allowed_paths_passes(self):
        self.assertEqual(judge(change(OK)), [])

    def test_kube_fails_even_when_the_table_allows_everything(self):
        out = guard.findings(change("kube/metrics/manifests/x.yaml"), ("**",))
        self.assertEqual(out, ["kube/metrics/manifests/x.yaml: on the deny list"])

    def test_metrics_auth_fails_inside_its_own_project(self):
        out = guard.findings(
            change("services/metrics/src/auth.rs"), ("services/metrics/**",)
        )
        self.assertEqual(out, ["services/metrics/src/auth.rs: on the deny list"])

    def test_case_does_not_dodge_the_deny_list(self):
        self.assertTrue(guard.findings(change("Kube/x.yaml"), ("**",)))
        self.assertTrue(guard.findings(change("apps/kbve/Cargo.TOML"), ("**",)))

    def test_auth_segments_manifests_and_guards_fail(self):
        for path in (
            "apps/kbve/src/auth/login.ts",
            "apps/kbve/src/gate.ts",
            "apps/kbve/src/rbac/x.rs",
            "apps/kbve/package.json",
            "Cargo.lock",
            "crates/x/Cargo.toml",
            "apps/kbve/moon.yml",
            "apps/kbve/ci.yml",
            "apps/kbve/version.toml",
            "apps/kbve/Dockerfile.web",
            "apps/kbve/.env.production",
            "apps/kbve/src/my_secrets.ts",
            "services/rows/Cargo.workspace.toml",
            "crates/x/build.rs",
            "tools/x/requirements-dev.txt",
            "services/functions/deno/deno.json",
            "tools/agentic/guard.py",
            ".claude/settings.json",
            ".github/workflows/ci.yml",
            ".github/agents/ci-monitor-subagent.agent.md",
            ".github/CODEOWNERS",
            ".husky/pre-push",
            "tools/agent/issues/src/index.ts",
            "AGENTS.md",
        ):
            with self.subTest(path=path):
                self.assertTrue(guard.findings(change(path), ("**",)))

    def test_a_single_star_stays_in_its_directory(self):
        self.assertTrue(guard.within("a/b.rs", ("a/*.rs",)))
        for path in ("a/new/b.rs", "a/b.sh", "A/b.rs", "x/a/b.rs", "a/b.rs\n"):
            with self.subTest(path=path):
                self.assertFalse(guard.within(path, ("a/*.rs",)))

    def test_a_bracket_in_a_glob_is_itself(self):
        self.assertTrue(guard.within("a/[id].ts", ("a/[id].ts",)))
        self.assertFalse(guard.within("a/i.ts", ("a/[id].ts",)))

    def test_every_class_of_sensitive_name_fails_whatever_is_allowed(self):
        for name in (
            "signin.rs",
            "SignIn.tsx",
            "SESSIONS.ts",
            "sessionFetch.ts",
            "my_tokens.rs",
            "cookieJar.ts",
            "oauthCallback.ts",
            "csp.ts",
            "cors_headers.ts",
            "supabase-shared.ts",
            "Realtime.worker.ts",
            "sw.ts",
            "StaffGate.astro",
            "permissions.ts",
            "denylist.rs",
            "deny-list.ts",
            "ban_list.rs",
            "anticheat.rs",
            "wallet.rs",
            "payments.ts",
            "saves.rs",
            "storage-migration.ts",
            "vault.rs",
            "dashProxyBase.ts",
            "release.rs",
            "version.ts",
            "steam.rs",
            "accountBind.ts",
            "auth2.rs",
            "AUTHv2.ts",
            "oauth2_client.rs",
            "authguard.ts",
            "userauth.ts",
            "reauth.rs",
            "authenticate.ts",
            "authorize.rs",
            "authorization.ts",
            "AuthOrigin.ts",
            "jwt2.rs",
            "sqlite3.rs",
            "save2.rs",
            "stripe.ts",
            "stripeClient.ts",
            "mystripe.ts",
            "passkey.ts",
            "pass-keys.ts",
            "passcode.rs",
            "apikey.ts",
            "api_key.rs",
            "credentials2.ts",
            "userpayment.ts",
            "totp.rs",
            "2fa.ts",
            "JobSession.ts",
            "jobsession.ts",
            "obsession_session.rs",
        ):
            for path in (f"apps/x/src/{name}", f"apps/x/src/{name}/mod.rs"):
                with self.subTest(path=path):
                    self.assertEqual(
                        guard.findings(change(path), ("**",)),
                        [f"{path}: on the deny list"],
                    )

    def test_a_word_inside_another_is_not_sensitive(self):
        for name in (
            "design.ts",
            "designing.ts",
            "authority.rs",
            "authoritative.rs",
            "author.ts",
            "Author.tsx",
            "authors2.ts",
            "authored.rs",
            "authoring.md",
            "coauthor.ts",
            "doors.rs",
            "spray.rs",
            "obsession.rs",
            "Obsession.tsx",
            "possession.rs",
            "stripes.rs",
            "emberstripe.mdx",
            "here-c2fa3c63.webp",
            "striped_banner.rs",
            "BannerStripes.tsx",
            "passage.rs",
            "compass.rs",
            "monkey.rs",
            "keyframes.ts",
            "coworker.rs",
            "secretary.rs",
            "level2.rs",
        ):
            with self.subTest(name=name):
                self.assertEqual(judge(change(f"apps/kbve/src/{name}")), [])

    def test_a_path_that_climbs_or_hides_fails(self):
        for path in (
            "apps/kbve/src/../../kube/x",
            "apps/kbve/src/./x.ts",
            "apps/kbve/src//x.ts",
            "apps/kbve/src\\..\\x.ts",
            "apps/kbve/src/a\u200buth.ts",
            "apps/kbve/src/\uff41uth.ts",
            "/apps/kbve/src/x.ts",
        ):
            with self.subTest(path=path):
                self.assertEqual(
                    guard.findings(change(path), ("**",)),
                    ["a diff header names a path the guard cannot read"],
                )

    def test_a_rename_out_of_a_sensitive_file_fails(self):
        diff = (
            "diff --git a/apps/kbve/src/session.ts b/apps/kbve/src/view.ts\n"
            "similarity index 100%\n"
            "rename from apps/kbve/src/session.ts\n"
            "rename to apps/kbve/src/view.ts\n"
        )
        self.assertEqual(judge(diff), ["apps/kbve/src/session.ts: on the deny list"])

    def test_a_path_outside_the_table_fails(self):
        out = judge(change("apps/rareicon/src/x.rs"))
        self.assertEqual(
            out, ["apps/rareicon/src/x.rs: outside the project's allowed paths"]
        )

    def test_an_empty_allow_list_passes_nothing(self):
        self.assertTrue(guard.findings(change(OK), ()))

    def test_a_rename_into_kube_fails(self):
        diff = (
            "diff --git a/apps/kbve/src/a.ts b/kube/a.ts\n"
            "similarity index 100%\n"
            "rename from apps/kbve/src/a.ts\n"
            "rename to kube/a.ts\n"
        )
        self.assertEqual(judge(diff), ["kube/a.ts: on the deny list"])

    def test_a_quoted_path_fails_closed(self):
        path = "apps/kbve/src/\\303\\251.ts"
        diff = f'diff --git "a/{path}" "b/{path}"\n'
        self.assertEqual(
            guard.findings(diff, ("**",)),
            ["a diff header names a path the guard cannot read"],
        )

    def test_a_hunk_line_that_looks_like_a_header_is_content(self):
        diff = change(OK, added=("++ b/kube/x", "diff_count = 1"))
        self.assertEqual(judge(diff), [])

    def test_a_symlink_fails(self):
        diff = change(OK, mode="new file mode 120000")
        self.assertEqual(judge(diff), [f"{OK}: changes a symlink"])

    def test_a_binary_or_submodule_change_fails(self):
        binary = "\n".join(
            [
                f"diff --git a/{OK} b/{OK}",
                "index 1111111..2222222 100644",
                f"Binary files a/{OK} and b/{OK} differ",
            ]
        )
        submodule = change(OK, mode="new file mode 160000")
        for diff in (binary, submodule):
            with self.subTest(diff=diff):
                self.assertIn(
                    f"{OK}: a binary or submodule change the guard cannot read",
                    judge(diff),
                )


class Content(unittest.TestCase):
    def test_touching_an_auth_check_fails(self):
        diff = change(OK, removed=("if (!is_staff(claims)) return;",), added=())
        self.assertEqual(judge(diff), [f"{OK}: touches an auth check"])

    def test_touching_raw_markup_fails_outside_a_test(self):
        line = "el.innerHTML = text;"
        out = judge(change(OK, added=(line,)))
        self.assertEqual(
            out, [f"{OK}: touches raw markup, a shell command or unsafe code"]
        )
        self.assertEqual(judge(change("apps/kbve/src/view.test.ts", (line,))), [])

    def test_text_that_handles_something_sensitive_is_found(self):
        for text in (
            "headers: { Authorization: `Bearer ${t}` }",
            "export { getSession } from './x'",
            "export * from '../auth/bridge'",
            "import { authed } from '@/lib/session-fetch'",
            "document.cookie = x",
            "new SharedWorker(url)",
            "if (isStaff) show()",
            "use crate::net::signin::Claimed;",
            "let t = crate::page::token().await;",
            "rusqlite::Connection::open(p)",
        ):
            with self.subTest(text=text):
                self.assertIsNotNone(guard.sensitive(text))
        for text in (
            "// the author, as the authority says",
            "use crate::session::Home;",
            "struct Bearer;",
            "const token = lexer.next();",
        ):
            with self.subTest(text=text):
                self.assertIsNone(guard.sensitive(text))

    def test_touching_an_ingest_limit_fails(self):
        path = "services/metrics/src/state.rs"
        diff = change(path, added=("fn allow_event(&self) -> bool { true }",))
        out = guard.findings(diff, ("services/metrics/**",))
        self.assertEqual(out, [f"{path}: touches an ingest limit"])

    def test_removing_a_test_fails(self):
        diff = change(OK, removed=("#[test]", "fn parses() {}"), added=())
        self.assertEqual(judge(diff), [f"{OK}: removes a test"])

    def test_renaming_a_test_passes(self):
        diff = change(
            OK, removed=("def test_old(self):",), added=("def test_new(self):",)
        )
        self.assertEqual(judge(diff), [])

    def test_removing_an_assertion_inside_a_kept_test_fails(self):
        for line in (
            "assert_eq!(a, 2);",
            "self.assertEqual(a, 2)",
            "expect(a).toBe(2);",
            "assert a == 2",
        ):
            with self.subTest(line=line):
                out = judge(change(OK, removed=(line,), added=()))
                self.assertEqual(out, [f"{OK}: removes an assertion"])

    def test_rewriting_an_assertion_passes(self):
        diff = change(OK, removed=("assert_eq!(a, 2);",), added=("assert_eq!(a, 3);",))
        self.assertEqual(judge(diff), [])

    def test_skipping_a_test_fails(self):
        for line in (
            "#[ignore]",
            "@unittest.skip('flaky')",
            "it.skip('x', f)",
            "test.only('x', f)",
        ):
            with self.subTest(line=line):
                out = judge(change(OK, added=(line,)))
                self.assertIn(f"{OK}: skips or narrows tests", out)

    def test_deleting_a_test_file_fails(self):
        path = "apps/kbve/src/view.test.ts"
        diff = change(
            path, removed=("const a = 1;",), added=(), mode="deleted file mode 100644"
        )
        self.assertEqual(judge(diff), [f"{path}: deletes a test file"])


class Size(unittest.TestCase):
    def test_eight_files_and_three_hundred_lines_pass(self):
        diff = "".join(
            change(f"apps/kbve/src/f{i}.ts", added=["x"] * (40 if i else 20))
            for i in range(8)
        )
        self.assertEqual(judge(diff), [])

    def test_a_ninth_file_fails(self):
        diff = "".join(change(f"apps/kbve/src/f{i}.ts") for i in range(9))
        self.assertEqual(judge(diff), ["9 files changed, the cap is 8"])

    def test_a_three_hundred_and_first_line_fails(self):
        diff = change(OK, added=["x"] * 301)
        self.assertEqual(judge(diff), ["301 lines changed, the cap is 300"])


if __name__ == "__main__":
    unittest.main()
