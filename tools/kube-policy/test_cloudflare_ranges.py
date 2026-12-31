import contextlib
import http.client
import io
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from collections import Counter
from pathlib import Path
from unittest import mock

import yaml

import cloudflare_ranges as cr

ROOT = Path(__file__).resolve().parents[2]
WANT = cr.networks(cr.LIST.read_text())
ALL = [str(n) for n in WANT]
TELL = cr.telling(WANT)
TOLD = str(min(n for n in WANT if n.version == 4))
# A private range standing for the cluster's own addresses, and a public one that is not Cloudflare's.
OWN = "198.51.100.0/24"
OTHER = "2001:4860::/32"


def policy(cidrs, kind="SecurityPolicy"):
    rules = [{"action": "Allow", "principal": {"clientCIDRs": cidrs}}]
    return kind, {"kind": kind, "metadata": {"name": "p"}, "spec": {"authorization": {"rules": rules}}}


class CloudflareRanges(unittest.TestCase):
    def manifest(self, *args, **kw):
        return cr.manifest_problems([policy(*args, **kw)], WANT)

    def test_the_repo_agrees_with_itself(self):
        self.assertEqual(cr.repo_problems(ROOT, WANT), [])

    def test_a_checkout_without_the_kube_tree_still_compares_the_copies_in_code(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            subprocess.run(["git", "init", "-q", d], check=True)
            for path in (*cr.RUST, cr.TYPESCRIPT):
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(ROOT / path, root / path)
            self.assertEqual(cr.repo_problems(root, WANT), [])
            rust = root / cr.RUST[0]
            rust.write_text(re.sub(r"\(0x6810_0000, 13\)", "(0x6810_0000, 14)", rust.read_text()))
            found = cr.repo_problems(root, WANT)
        self.assertTrue(found and all(f.startswith(f"{cr.RUST[0]}: ") for f in found), found)

    def test_a_whole_copy_passes_in_any_order(self):
        self.assertEqual(self.manifest(sorted(ALL)), [])

    def test_external_manifests_and_github_code_are_checked_separately(self):
        with tempfile.TemporaryDirectory() as d, tempfile.TemporaryDirectory() as w:
            checkout, workspace = Path(d), Path(w)
            subprocess.run(["git", "init", "-q", d], check=True)
            for path in (*cr.RUST, cr.TYPESCRIPT):
                (checkout / path).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(ROOT / path, checkout / path)
                (workspace / path).parent.mkdir(parents=True, exist_ok=True)
                (workspace / path).write_text("not a code copy\n")
            visitor = workspace / cr.VISITOR
            visitor.parent.mkdir(parents=True)
            visitor.write_text(yaml.safe_dump(policy(ALL)[1]))
            with mock.patch.object(cr.kube_tree, "EXTERNAL", True), mock.patch.object(cr.kube_tree, "ROOT", workspace):
                (workspace / "open-hosts.txt").write_text("direct.example.test\n")
                with mock.patch.dict(os.environ, {cr.OPEN_HOSTS: "open-hosts.txt"}):
                    self.assertEqual(cr.open_hosts(), {"direct.example.test"})
                with mock.patch.dict(os.environ, {cr.OPEN_HOSTS: "../outside.txt"}), self.assertRaises(SystemExit):
                    cr.open_hosts()
                self.assertEqual(cr.repo_problems(checkout, WANT), [])
                unread = workspace / cr.KUBE / "unread.txt"
                unread.write_text(TOLD)
                found = cr.repo_problems(checkout, WANT)
                self.assertTrue(any("kube/unread.txt: names Cloudflare" in p for p in found), found)
                unread.unlink()
                rust = checkout / cr.RUST[0]
                rust.write_text(re.sub(r"\(0x6810_0000, 13\)", "(0x6810_0000, 14)", rust.read_text()))
                found = cr.repo_problems(checkout, WANT)
                self.assertTrue(found and all(p.startswith(cr.RUST[0]) for p in found), found)

    def test_external_workspace_defaults_to_checkout_open_hosts(self):
        expected = {
            line.partition("#")[0].strip()
            for line in Path(cr.__file__).with_name("open-hosts.txt").read_text().splitlines()
        } - {""}
        with tempfile.TemporaryDirectory() as d:
            with mock.patch.object(cr.kube_tree, "EXTERNAL", True), \
                    mock.patch.object(cr.kube_tree, "ROOT", Path(d)), \
                    mock.patch.dict(os.environ, {cr.OPEN_HOSTS: ""}):
                self.assertEqual(cr.open_hosts(), expected)

    def test_a_range_missing_from_a_policy_is_named(self):
        found = self.manifest([c for c in ALL if c != "172.64.0.0/13"])
        self.assertEqual(len(found), 1)
        self.assertIn("lacks 172.64.0.0/13", found[0])

    def test_a_policy_admits_nobody_else(self):
        for extra in (OWN, OTHER, "0.0.0.0/0"):
            self.assertIn(extra, self.manifest([*ALL, extra])[0])

    def test_our_own_addresses_may_stand_beside_trusted_proxies(self):
        self.assertEqual(self.manifest([*ALL, OWN], kind="ClientTrafficPolicy"), [])
        self.assertIn(OTHER, self.manifest([*ALL, OTHER], kind="ClientTrafficPolicy")[0])

    def test_a_list_of_other_addresses_is_no_copy(self):
        self.assertEqual(self.manifest([OWN, "192.0.2.7/32"]), [])

    def test_one_bad_entry_does_not_hide_the_list(self):
        widened = ["104.16.0.0/11" if c == "104.16.0.0/13" else c for c in ALL]
        for cidrs, named in ((widened, "104.16.0.0/11"), ([*ALL, "192.0.2.1/24"], "192.0.2.1/24"), ([*ALL, 7], "7")):
            self.assertIn(named, self.manifest(cidrs)[0])
            self.assertIn("is no valid range", self.manifest(cidrs)[0])

    def test_a_second_rule_or_the_default_lets_nobody_else_in(self):
        for cidrs in (["0.0.0.0/0"], [OWN], ["192.0.2.1/24"], None):
            kind, doc = policy(ALL)
            principal = {"clientCIDRs": cidrs} if cidrs else {"headers": [{"name": "x"}]}
            doc["spec"]["authorization"]["rules"].append({"name": "more", "action": "Allow", "principal": principal})
            self.assertIn("rule more admits others", cr.manifest_problems([(kind, doc)], WANT)[0])
        kind, doc = policy(ALL)
        doc["spec"]["authorization"]["defaultAction"] = "Allow"
        self.assertIn("by default", cr.manifest_problems([(kind, doc)], WANT)[0])

    def test_a_rule_may_ban_any_address(self):
        for banned in ([OTHER], ["173.245.48.0/20"], ["104.16.0.0/13", "192.0.2.1/24"]):
            kind, doc = policy(ALL)
            ban = {"action": "Deny", "principal": {"clientCIDRs": banned}}
            doc["spec"]["authorization"]["rules"].insert(0, ban)
            self.assertEqual(cr.manifest_problems([(kind, doc)], WANT), [])
            doc["spec"]["authorization"]["rules"][1]["principal"]["clientCIDRs"] = ALL[1:]
            self.assertIn("lacks", cr.manifest_problems([(kind, doc)], WANT)[0])

    def test_a_banned_range_is_read_like_the_copy_beside_it(self):
        _, doc = policy(ALL)
        ban = {"action": "Deny", "principal": {"clientCIDRs": [TOLD]}}
        doc["spec"]["authorization"]["rules"].insert(0, ban)
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            subprocess.run(["git", "init", "-q", d], check=True)
            (root / "p.yaml").write_text(yaml.safe_dump(doc))
            (root / "ban.yaml").write_text(yaml.safe_dump({**doc, "spec": {"authorization": {"rules": [ban]}}}))
            copies = Counter()
            docs = ((p.relative_to(root), x) for p, x in cr.read(root, []))
            self.assertEqual(cr.manifest_problems(docs, WANT, copies), [])
            self.assertEqual(copies, {"p.yaml": 2, "ban.yaml": 1})
            self.assertEqual(cr.unknown_copies(cr.mentions(root, TELL), copies), [])

    def test_a_copy_it_cannot_read_is_named(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            subprocess.run(["git", "init", "-q", d], check=True)
            (root / "block.yaml").write_text(f"from:\n  - ipBlock: {{cidr: {TOLD}}}\n")
            (root / "new.rs").write_text("(0x6715f400, 22)\n")
            (root / "known.yaml").write_text(f"- {TOLD}\n")
            (root / "notes.md").write_text(TOLD)
            found = cr.unknown_copies(cr.mentions(root, TELL), {"known.yaml": 1})
        self.assertEqual([f.partition(":")[0] for f in found], ["block.yaml", "new.rs"])

    def test_a_second_unread_copy_in_a_known_file_is_named(self):
        self.assertEqual(len(cr.unknown_copies({"a.yaml": 2}, {"a.yaml": 1})), 1)

    def test_a_changed_range_in_code_is_seen(self):
        for path in cr.RUST:
            text = (ROOT / path).read_text()
            self.assertEqual(cr.rust_ranges(text), WANT)
            self.assertNotEqual(cr.rust_ranges(re.sub(r"\(0x6810_0000, 13\)", "(0x6810_0000, 14)", text)), WANT)
            self.assertNotEqual(cr.rust_ranges(text.replace("(0x2606_4700", "// (0x2606_4700")), WANT)
        text = (ROOT / cr.TYPESCRIPT).read_text()
        self.assertEqual(cr.typescript_ranges(text), WANT)
        self.assertNotEqual(cr.typescript_ranges(text.replace('"104.16.0.0/13",', "")), WANT)

    def test_a_row_in_code_is_read_or_refused(self):
        rust, typescript = ((ROOT / p).read_text() for p in (cr.RUST[0], cr.TYPESCRIPT))
        v4, text = "(0x6810_0000, 13)", '"104.16.0.0/13"'
        for off in ("// {}", "/* {} */"):
            self.assertNotEqual(cr.rust_ranges(rust.replace(v4 + ",", off.format(v4 + ","))), WANT)
            self.assertNotEqual(cr.typescript_ranges(typescript.replace(text + ",", off.format(text + ","))), WANT)
        for more in ("(0, 0)", "OTHERS[0]"):
            with self.assertRaises(ValueError):
                cr.rust_ranges(rust.replace(v4, f"{v4}, {more}"))
        for more in ("...OTHERS", "'0.0.0.0/0'"):
            with self.assertRaises(ValueError):
                cr.typescript_ranges(typescript.replace(text, f"{text}, {more}"))

    def test_one_string_of_two_ranges_is_no_range_in_typescript(self):
        text = (ROOT / cr.TYPESCRIPT).read_text()
        with self.assertRaises(ValueError):
            cr.typescript_ranges(text.replace('"104.16.0.0/13"', '"104.16.0.0/13 104.24.0.0/14"'))

    def tree(self, **files):
        """repo_problems of a tree whose kube tree holds the two files that matter, or what files puts there."""
        limit, visitor = f"{cr.KUBE}/site/manifests/{cr.LIMIT}", cr.VISITOR
        docs = {limit: policy(ALL)[1], visitor: policy([*ALL, OWN], kind="ClientTrafficPolicy")[1]}
        docs.update({{"limit": limit, "visitor": visitor}[k]: doc for k, doc in files.items()})
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            subprocess.run(["git", "init", "-q", d], check=True)
            for path, doc in docs.items():
                if doc:
                    (root / path).parent.mkdir(parents=True)
                    (root / path).write_text(yaml.safe_dump(doc))
            return [f for f in cr.repo_problems(root, WANT) if f.replace("\\", "/").startswith(f"{cr.KUBE}/")]

    def test_a_file_that_must_admit_cloudflare_is_named_without_it(self):
        self.assertEqual(self.tree(), [])
        for name, kind, cidrs in (
            ("limit", "SecurityPolicy", ["0.0.0.0/0"]),
            ("visitor", "ClientTrafficPolicy", [OWN]),
        ):
            found = self.tree(**{name: policy(cidrs, kind=kind)[1]})
            self.assertEqual(len(found), 1)
            self.assertIn("admits no Cloudflare range", found[0])

    def test_a_limit_turned_round_is_named(self):
        _, doc = policy(ALL)
        doc["spec"]["authorization"]["rules"][0]["action"] = "Deny"
        doc["spec"]["authorization"]["defaultAction"] = "Allow"
        self.assertIn("admits no Cloudflare range", self.tree(limit=doc)[0])

    def test_the_proxy_list_stays(self):
        self.assertIn(cr.VISITOR, self.tree(visitor=None)[0])

    def routes(self, limit=("r",), hosts=("a.example",), resources=("route.yaml", cr.LIMIT), ns="n", gateway=cr.GATEWAY, **ref):
        here = Path("kube/site/manifests")
        route = {"kind": "HTTPRoute", "metadata": {"name": "r"}, "spec": {"hostnames": list(hosts), "parentRefs": [{"name": gateway}]}}
        if ns:
            route["metadata"]["namespace"] = ns
        docs = [(here / "route.yaml", route)]
        if limit:
            _, doc = policy(ALL)
            doc["metadata"]["namespace"] = "n"
            doc["spec"]["targetRefs"] = [{"kind": "HTTPRoute", "name": name, **ref} for name in limit]
            docs.append((here / cr.LIMIT, doc))
        if resources is not None:
            docs.append((here / "kustomization.yaml", {"resources": list(resources)}))
        return cr.route_problems(docs)

    def test_a_limited_route_passes(self):
        self.assertEqual(self.routes(), [])
        self.assertEqual(self.routes(resources=None), [])
        self.assertEqual(self.routes(ns=None), [])

    def test_a_site_without_a_limit_is_named(self):
        for ns in ("n", None):
            self.assertIn("a.example answers without Cloudflare", self.routes(limit=(), ns=ns)[0])
        self.assertIn("every name answers", self.routes(limit=(), hosts=())[0])
        self.assertEqual(self.routes(limit=(), gateway="supabase-gateway"), [])

    def test_a_limit_of_no_route_is_named(self):
        self.assertIn("no such HTTPRoute", self.routes(limit=("r", "renamed"))[0])
        self.assertIn("no such HTTPRoute", " ".join(self.routes(ns="other")))

    def test_a_limit_of_another_kind_or_of_one_rule_is_none(self):
        for ref in ({"kind": "Gateway"}, {"kind": "GRPCRoute"}, {"sectionName": "one"}):
            self.assertIn("a.example answers without Cloudflare", self.routes(**ref)[0])

    def test_a_limit_the_kustomization_leaves_out_is_named(self):
        self.assertIn("never deployed", self.routes(resources=("route.yaml",))[0])

    def test_a_name_reached_directly_is_never_limited(self):
        host = "direct.example.test"
        with mock.patch.object(cr, "OPEN", {host}):
            self.assertEqual(self.routes(limit=(), hosts=(host,)), [])
            self.assertIn(f"{host} is reached without Cloudflare", self.routes(hosts=("a.example", host))[0])

    def test_the_names_reached_directly_come_from_the_file_named(self):
        with tempfile.TemporaryDirectory() as d:
            names = Path(d) / "open-hosts.txt"
            names.write_text("# not for the repository\nb.example.test\n\n  a.example.test  # a game server\n")
            with mock.patch.dict(os.environ, {cr.OPEN_HOSTS: str(names)}):
                self.assertEqual(cr.open_hosts(), {"a.example.test", "b.example.test"})
            with mock.patch.dict(os.environ, {cr.OPEN_HOSTS: str(Path(d) / "gone.txt")}), self.assertRaises(SystemExit):
                cr.open_hosts()

    def test_the_search_follows_the_list(self):
        for gone in WANT:
            rest = WANT - {gone}
            if gone.version == 4:
                self.assertIsNone(re.search(cr.telling(rest), str(gone)))
            self.assertTrue(any(re.search(cr.telling(rest), str(n)) for n in rest))
        rust = (ROOT / cr.RUST[0]).read_text()
        for net in (n for n in WANT if n.version == 4):
            self.assertEqual(len(re.findall(cr.telling({net}), rust, re.I)), 1, net)

    def test_an_answer_that_breaks_off_is_asked_again(self):
        broken, full = (mock.MagicMock() for _ in range(2))
        broken.__enter__.return_value.read.side_effect = http.client.IncompleteRead(b"173.", 400)
        full.__enter__.return_value.read.return_value = b"173.245.48.0/20\n"
        with mock.patch("urllib.request.urlopen", side_effect=[broken, full]) as asked, mock.patch("time.sleep"):
            self.assertEqual(cr.fetch("https://example.invalid"), cr.networks("173.245.48.0/20"))
        self.assertEqual(asked.call_count, 2)

    def test_an_empty_answer_is_asked_again(self):
        empty, full = (mock.MagicMock() for _ in range(2))
        empty.__enter__.return_value.read.return_value = b""
        full.__enter__.return_value.read.return_value = b"173.245.48.0/20\n"
        with mock.patch("urllib.request.urlopen", side_effect=[empty, full]) as asked, mock.patch("time.sleep"):
            self.assertEqual(cr.fetch("https://example.invalid"), cr.networks("173.245.48.0/20"))
        self.assertEqual(asked.call_count, 2)

    def test_a_policy_inside_a_list_object_is_still_a_policy(self):
        _, doc = policy([*ALL, OWN])
        self.assertIn("SecurityPolicy/p", cr.manifest_problems([("f", {"kind": "List", "items": [doc]})], WANT)[0])

    def test_a_trusted_proxy_is_never_everybody(self):
        for extra in ("0.0.0.0/0", "::/0", "2000::/3"):
            self.assertIn(extra, self.manifest([*ALL, extra], kind="ClientTrafficPolicy")[0])

    def test_a_table_that_moved_is_an_error_not_a_pass(self):
        for parse in (cr.rust_ranges, cr.typescript_ranges):
            with self.assertRaises(ValueError):
                parse("nothing here")

    def live(self, **published):
        out = io.StringIO()
        with (
            mock.patch.object(cr, "repo_problems", return_value=[]),
            mock.patch.object(cr, "published", **published),
            contextlib.redirect_stderr(out),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            return cr.main(["--live"]), out.getvalue()

    def test_live(self):
        self.assertEqual(self.live(return_value=WANT), (0, ""))
        code, said = self.live(return_value=WANT | cr.networks("192.0.2.0/24"))
        self.assertEqual(code, 1)
        self.assertIn("lacks 192.0.2.0/24", said)
        self.assertIn("Cloudflare changed its ranges", said)

    def test_no_answer_fails_and_is_not_called_a_change(self):
        code, said = self.live(side_effect=RuntimeError("no list of ranges"))
        self.assertEqual(code, 1)
        self.assertNotIn("changed its ranges", said)

    def test_a_page_that_is_no_list_is_refused(self):
        page = mock.MagicMock()
        page.__enter__.return_value.read.return_value = b"<html>busy</html>"
        with (
            mock.patch("urllib.request.urlopen", return_value=page) as asked,
            mock.patch("time.sleep"),
            self.assertRaises(RuntimeError),
        ):
            cr.fetch("https://example.invalid")
        self.assertEqual(asked.call_count, 3)


if __name__ == "__main__":
    unittest.main()
