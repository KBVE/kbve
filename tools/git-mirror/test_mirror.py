import functools
import http.server
import importlib.util
import json
import os
import shutil
import subprocess
import tempfile
import threading
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
REAL_ROOT = HERE.parents[1]


def load_mirror():
    spec = importlib.util.spec_from_file_location("mirror", HERE / "mirror.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def sh(*args, cwd, stdin=None):
    return subprocess.run(args, cwd=cwd, stdin=stdin, check=True, capture_output=True).stdout


# Planted values are assembled at runtime so this file never holds a string
# that a scanner, including this one, would flag.
FAKES = {
    "aws.proto": 'k = "AKIA' + "ABCDEFGHIJKLMNOP" + '";\n',
    "pkey.proto": "-----BEGIN OPENSSH " + "PRIVATE KEY-----\n",
    "pgp.proto": "-----BEGIN PGP " + "PRIVATE KEY BLOCK-----\n",
    "gh.proto": "t = ghp_" + "a" * 36 + "\n",
    "gl.proto": "t = glpat-" + "b" * 20 + "\n",
    "slack.proto": "t = xoxb-" + "1" * 12 + "\n",
    "llm.proto": "k = sk-ant-" + "c" * 40 + "\n",
    "url.proto": 'u = "postgres://u:' + "hunter22" + '@db/x"\n',
    "assign.proto": 'api_key = "' + "abcd1234efgh5678" + '"\n',
    "jwt.proto": "eyJ" + "a" * 12 + ".eyJ" + "b" * 12 + "." + "c" * 12 + "\n",
    "discord.proto": "t = M" + "T" * 23 + "." + "G" * 6 + "." + "x" * 27 + "\n",
    "npm.proto": "t = npm_" + "d" * 36 + "\n",
    "age.proto": "AGE-SECRET-KEY-1" + "Q" * 58 + "\n",
    "hf.proto": "t = hf_" + "e" * 34 + "\n",
    "groq.proto": "t = gsk_" + "f" * 48 + "\n",
    "entropy.proto": 'x = "' + "q8Zk3VnR7tLw2XcJ9mYb4HsD6pFgA1eU" + '"\n',
    "host.proto": "h = web.demo" + ".svc.cluster" + ".local\n",
    "ip.proto": "a = 10.10" + ".0.4\n",
    "mail.proto": "owner = someone" + "@gmail.com\n",
    "forgejo.proto": "t = " + "0123456789abcdef" * 2 + "01234567\n",
    "unquoted.proto": "PASSWORD=" + "hunter2hunter2\n",
    "supabase.proto": "k = sb_secret_" + "g" * 20 + "\n",
    "cgnat.proto": "a = 100.64" + ".1.2\n",
    "lan.proto": "h = nas.home" + ".lan\n",
    "ula.proto": "a = fd7a:115c" + ":a1e0::1\n",
}
MARKERS = [v.strip() for v in FAKES.values()]
CLEAN = {
    "kbve/item/v1/item.proto": 'syntax = "proto3";\npackage kbve.item.v1;\nmessage Item { string token = 1; string password = 2; }\n',
    "kbve/common/v1/key_value.proto": 'syntax = "proto3";\nmessage KeyValue { string key = 1; }\n',
    "buf.yaml": "version: v2\n",
    "README.md": "# proto\n",
}
REAL_TOML = (HERE / "public.toml").read_text()
# The entry is the fixture's; the guard is the one that ships.
TOML = """
[[mirror]]
repo = "proto"
path = "schemas/proto"
description = "test"
exclude = ["moon.yml"]

""" + REAL_TOML[REAL_TOML.index("[guard]"):]


class Fixture(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name) / "repo"
        self.folder = self.root / "schemas/proto"
        for rel, text in CLEAN.items():
            self.write(rel, text)
        tool = self.root / "tools/git-mirror"
        tool.mkdir(parents=True)
        (tool / "public.toml").write_text(TOML)
        (tool / "moon.yml").write_text("        inputs:\n            - '/schemas/proto/**/*'\n")
        self.m = load_mirror()
        self.m.ROOT = self.root
        self.m.ALLOWLIST = tool / "public.toml"
        self.m.REVIEWED = tool / "reviewed"
        self.m.LICENSES = tool / "licenses"
        self.m.MOON = tool / "moon.yml"
        self.entries, self.guard = self.m.load()
        self.entry = self.entries[0]
        self.review()

    def tearDown(self):
        self.tmp.cleanup()

    def write(self, rel, text, mode=None):
        f = self.folder / rel
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_bytes(text if isinstance(text, bytes) else text.encode())
        if mode:
            f.chmod(mode)

    def tree(self):
        return self.m.TreeSource("a" * 40, "2026-01-01T00:00:00Z")

    def review(self):
        src = self.tree()
        keep, held = self.m.screen(self.entry, src, self.guard)
        names = [r for r, *_ in keep] + [r for r, why in held
                                         if why in ("not reviewed", "changed since review")]
        self.m.REVIEWED.mkdir(exist_ok=True)
        (self.m.REVIEWED / "proto.txt").write_text(
            "".join(f"{self.m.sha256(src.read(self.entry, r))}  {r}\n" for r in sorted(names)))

    def held(self, src=None):
        _, held = self.m.screen(self.entry, src or self.tree(), self.guard)
        return dict(held)

    def build(self, out, src=None, carry=None):
        self.m.build(self.entry, src or self.tree(), out, self.guard, carry)
        return out / "kbve/proto.git"

    def all_object_bytes(self, bare):
        """Every object on disk, reachable or not, as git would serve it."""
        out = sh("git", "cat-file", "--batch-all-objects", "--batch", "--unordered", cwd=bare)
        return out


class Screening(Fixture):
    def test_a_secret_added_to_a_reviewed_file_is_held(self):
        for name, text in FAKES.items():
            with self.subTest(name=name):
                self.write("buf.yaml", "version: v2\n" + text)
                self.assertNotIn(self.held().get("buf.yaml"), (None, "changed since review"), name)

    def test_every_planted_credential_is_held(self):
        for name, text in FAKES.items():
            self.write(f"kbve/{name}", text)
        self.review()  # review must not excuse a secret
        held = self.held()
        for name in FAKES:
            self.assertIn(f"kbve/{name}", held, f"{name} was not held back")
            self.assertNotEqual(held[f"kbve/{name}"], "not reviewed", name)

    def test_field_names_are_not_secrets(self):
        self.assertEqual(self.held(), {})

    def test_deny_names_ignore_case(self):
        names = (".ENV", "Server.PEM", "deploy.KEY", "Client_Secret.proto", "ID_RSA",
                 "Secret.TXT", "secrets/plain.proto")
        for name in names:
            self.write(f"kbve/{name}", "x\n")
        self.review()
        held = self.held()
        for name in names:
            self.assertIn(f"kbve/{name}", held, name)

    def test_hidden_files_are_held(self):
        self.write(".gitattributes", "* export-subst\n")
        self.write("kbve/.npmrc", "registry=x\n")
        self.review()
        held = self.held()
        self.assertIn(".gitattributes", held)
        self.assertIn("kbve/.npmrc", held)

    def test_new_and_edited_files_wait_for_review(self):
        self.write("kbve/fresh.proto", "message Fresh {}\n")
        self.write("buf.yaml", "version: v2\n# edited\n")
        self.assertEqual(self.held(), {"kbve/fresh.proto": "not reviewed",
                                       "buf.yaml": "changed since review"})

    def test_an_unread_edit_keeps_the_reviewed_version_public(self):
        out = Path(self.tmp.name) / "out"
        self.build(out)
        self.write("buf.yaml", "version: v2\n# not yet read\n")
        bare = self.build(out)
        self.assertEqual(sh("git", "show", "main:buf.yaml", cwd=bare), b"version: v2\n")
        self.review()
        self.build(out)
        self.assertIn(b"not yet read", sh("git", "show", "main:buf.yaml", cwd=bare))

    def test_binary_and_oversize_are_held(self):
        self.write("kbve/blob.proto", b"a\0b")
        self.write("kbve/big.proto", "x" * 300_000)
        self.review()
        held = self.held()
        self.assertIn("kbve/blob.proto", held)
        self.assertIn("kbve/big.proto", held)

    def test_symlink_out_of_the_folder_is_never_read(self):
        outside = Path(self.tmp.name) / "outside.txt"
        outside.write_text("PRIVATE-OUTSIDE\n")
        (self.folder / "kbve/link.proto").symlink_to(outside)
        (self.folder / "linkdir").symlink_to(Path(self.tmp.name), target_is_directory=True)
        self.review()
        out = Path(self.tmp.name) / "out"
        bare = self.build(out)
        self.assertNotIn(b"PRIVATE-OUTSIDE", self.all_object_bytes(bare))

    def test_published_bytes_are_the_screened_bytes(self):
        clean = self.tree()
        poisoned = self.folder / "buf.yaml"

        class Swapping(type(clean)):
            def read(inner, entry, rel):
                data = super().read(entry, rel)
                if rel == "buf.yaml":
                    poisoned.write_text("pw = postgres://u:" + "hunter22" + "@db/x\n")
                return data

        bare = self.build(Path(self.tmp.name) / "out", Swapping("a" * 40, "2026-01-01T00:00:00Z"))
        self.assertNotIn(b"hunter22", self.all_object_bytes(bare))


class Allowlist(Fixture):
    def bad(self, path):
        self.m.ALLOWLIST.write_text(TOML.replace('path = "schemas/proto"', f'path = "{path}"'))
        with self.assertRaises(SystemExit):
            self.m.load()

    def test_unpublishable_paths_are_refused(self):
        for path in ("kube/argocd", "docker/base", "../etc", "schemas/../kube", ".git", "",
                     "schemas/.hidden", "/", "Kube/argocd"):
            with self.subTest(path=path):
                self.bad(path)

    def test_the_check_task_has_to_watch_every_listed_folder(self):
        self.m.check_inputs(self.entries)
        self.m.MOON.write_text("        inputs:\n            - '/schemas/other/**/*'\n")
        with self.assertRaises(SystemExit):
            self.m.check_inputs(self.entries)


class Built(Fixture):
    def test_repo_holds_only_screened_content(self):
        for name, text in FAKES.items():
            self.write(f"kbve/{name}", text)
        self.write(".env", "TOKEN=x\n")
        bare = self.build(Path(self.tmp.name) / "out")
        blob = self.all_object_bytes(bare)
        for marker in MARKERS:
            self.assertNotIn(marker.encode(), blob, marker)

    def test_no_stray_objects_survive_a_build(self):
        out = Path(self.tmp.name) / "out"
        bare = self.build(out)
        plant = lambda data: subprocess.run(["git", "hash-object", "-w", "--stdin"], cwd=bare,
                                            input=data, check=True, capture_output=True)
        plant(b"STRAY-PRIVATE\n")
        self.build(out)  # unchanged tree
        self.assertNotIn(b"STRAY-PRIVATE", self.all_object_bytes(bare))
        self.write("buf.yaml", "version: v2\n# edit\n")
        plant(b"STRAY-AGAIN\n")
        self.build(out)  # changed tree
        self.assertNotIn(b"STRAY-AGAIN", self.all_object_bytes(bare))

    def test_carry_takes_commits_not_files(self):
        out = Path(self.tmp.name) / "out"
        bare = self.build(out)
        (bare / "hooks").mkdir()
        (bare / "hooks/reference-transaction").write_text("#!/bin/sh\ntouch /tmp/pwned\n")
        (bare / "leak").symlink_to("/etc/passwd")
        with open(bare / "config", "a") as f:
            f.write("[remote \"origin\"]\n\turl = https://private.example/repo.git\n")
        bare2 = self.build(Path(self.tmp.name) / "out2", carry=out)
        self.assertFalse((bare2 / "hooks").exists())
        self.assertFalse((bare2 / "leak").exists())
        self.assertNotIn("private.example", (bare2 / "config").read_text())

    def test_a_secret_in_carried_history_stops_the_build(self):
        out = Path(self.tmp.name) / "out"
        bare = self.build(out)
        blob = subprocess.run(["git", "hash-object", "-w", "--stdin"], cwd=bare, check=True,
                              input=FAKES["aws.proto"].encode(), capture_output=True).stdout.strip()
        tree = subprocess.run(["git", "mktree"], cwd=bare, check=True, capture_output=True,
                              input=b"100644 blob " + blob + b"\tleak.txt\n").stdout.strip()
        commit = sh("git", "-c", "user.name=t", "-c", "user.email=t@t", "commit-tree",
                    tree.decode(), "-p", "main", "-m", "x", cwd=bare).strip()
        sh("git", "update-ref", "refs/heads/main", commit.decode(), cwd=bare)
        with self.assertRaises(SystemExit):
            self.build(Path(self.tmp.name) / "out2", carry=out)

    def test_snapshots_are_authored_by_a_placeholder_unless_configured(self):
        author = lambda bare: sh("git", "log", "-1", "--format=%an <%ae> %cn <%ce>",
                                 cwd=bare).decode().strip()
        with mock.patch.dict(os.environ):
            os.environ.pop("GIT_MIRROR_NAME", None)
            os.environ.pop("GIT_MIRROR_EMAIL", None)
            default = author(self.build(Path(self.tmp.name) / "out"))
            os.environ.update(GIT_MIRROR_NAME="Mirror Bot", GIT_MIRROR_EMAIL="bot@example.org")
            configured = author(self.build(Path(self.tmp.name) / "out2"))
        self.assertEqual(default, "KBVE <mirror@example.invalid> KBVE <mirror@example.invalid>")
        self.assertEqual(configured, "Mirror Bot <bot@example.org> Mirror Bot <bot@example.org>")

    def test_served_files_are_only_what_a_clone_needs(self):
        bare = self.build(Path(self.tmp.name) / "out")
        files = {p.relative_to(bare).as_posix() for p in bare.rglob("*") if p.is_file()}
        allowed = {"HEAD", "config", "description", "info/refs", "objects/info/packs", "packed-refs",
                   "objects/info/alternates", "objects/info/http-alternates"}
        extra = {f for f in files if f not in allowed and not f.startswith("objects/pack/")
                 and not f.startswith("refs/")}
        self.assertEqual(extra, set())

    def test_rebuild_is_identical_and_carry_continues(self):
        out = Path(self.tmp.name) / "out"
        head = lambda b: sh("git", "rev-parse", "main", cwd=b).strip()
        first = head(self.build(out))
        out2 = Path(self.tmp.name) / "out2"
        self.assertEqual(head(self.build(out2, carry=out)), first)
        self.write("buf.yaml", "version: v2\n# edit\n")
        self.review()
        out3 = Path(self.tmp.name) / "out3"
        bare3 = self.build(out3, carry=out2)
        self.assertEqual(sh("git", "rev-parse", "main^", cwd=bare3).strip(), first)

    def test_an_unchanged_carry_keeps_the_pack_names(self):
        packs = lambda b: sorted(p.name for p in (b / "objects/pack").iterdir())
        out = Path(self.tmp.name) / "out"
        first = packs(self.build(out))
        self.assertTrue(first)
        self.assertEqual(packs(self.build(Path(self.tmp.name) / "out2", carry=out)), first)

    def release(self, n, carry):
        self.write("buf.yaml", f"version: v2\n# release {n}\n")
        self.review()
        return self.build(Path(self.tmp.name) / f"release{n}", carry=carry)

    def packs(self, bare):
        return {p.name for p in (bare / "objects/pack").glob("*.pack")}

    def test_a_release_adds_one_pack_of_only_what_changed(self):
        out = Path(self.tmp.name) / "out"
        first = self.packs(self.build(out))
        bare = self.release(1, out)
        self.assertLess(first, self.packs(bare))
        (added,) = self.packs(bare) - first
        with open((bare / "objects/pack" / added).with_suffix(".idx"), "rb") as idx:
            listed = sh("git", "show-index", cwd=bare, stdin=idx)
        # One commit, one tree, one blob.
        self.assertEqual(len(listed.splitlines()), 3)
        sh("git", "fsck", "--strict", cwd=bare)

    def test_packs_are_consolidated_past_the_limit(self):
        self.m.MAX_PACKS = 3
        carry, counts = Path(self.tmp.name) / "out", []
        self.build(carry)
        for n in range(1, 5):
            bare = self.release(n, carry)
            carry = bare.parents[1]
            counts.append(len(self.packs(bare)))
        self.assertEqual(counts, [2, 3, 1, 2])
        self.assertEqual(sh("git", "rev-list", "--count", "main", cwd=bare).strip(), b"5")
        sh("git", "fsck", "--strict", cwd=bare)

    def test_a_packed_stray_is_not_carried(self):
        out = Path(self.tmp.name) / "out"
        bare = self.build(out)
        oid = subprocess.run(["git", "hash-object", "-w", "--stdin"], cwd=bare, check=True,
                             input=b"STRAY-PACKED\n", capture_output=True).stdout
        subprocess.run(["git", "pack-objects", "-q", "objects/pack/pack"], cwd=bare, check=True,
                       input=oid, capture_output=True)
        sh("git", "prune-packed", cwd=bare)
        bare2 = self.build(Path(self.tmp.name) / "out2", carry=out)
        self.assertNotIn(b"STRAY-PACKED", self.all_object_bytes(bare2))

    def test_only_packs_are_carried_from_the_pack_folder(self):
        out = Path(self.tmp.name) / "out"
        packs = self.build(out) / "objects/pack"
        (packs / "notes.txt").write_text("x")
        (packs / "pack-link.pack").symlink_to("/etc/passwd")
        bare2 = self.build(Path(self.tmp.name) / "out2", carry=out)
        names = {p.name for p in (bare2 / "objects/pack").iterdir()}
        self.assertFalse(names & {"notes.txt", "pack-link.pack"})

    def test_a_pull_fetches_one_pack_and_an_unchanged_repo_none(self):
        self.write("kbve/bulk.proto", "".join(f"// {i * i * 7919 % 1000003}\n" for i in range(15_000)))
        self.review()
        live, fetched = Path(self.tmp.name) / "live", []

        class Handler(http.server.SimpleHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def copyfile(self, source, outputfile):
                data = source.read()
                if self.path.endswith(".pack"):
                    fetched.append(len(data))
                outputfile.write(data)

        out = Path(self.tmp.name) / "out"
        self.build(out)
        live.symlink_to(out)
        server = http.server.ThreadingHTTPServer(
            ("127.0.0.1", 0), functools.partial(Handler, directory=str(live)))
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        dest = Path(self.tmp.name) / "clone"
        sh("git", "-c", "http.proxy=", "clone", "-q",
           f"http://127.0.0.1:{server.server_port}/kbve/proto.git", str(dest), cwd=self.tmp.name)
        whole = sum(fetched)
        pull = lambda: sh("git", "-c", "http.proxy=", "pull", "-q", "--ff-only", cwd=dest)

        def serve(root):
            live.unlink()
            live.symlink_to(root)
            fetched.clear()

        serve(self.release(1, out).parents[1])
        pull()
        self.assertEqual(len(fetched), 1)
        self.assertLess(fetched[0] * 10, whole)
        self.assertIn("release 1", (dest / "buf.yaml").read_text())

        same = Path(self.tmp.name) / "same"
        self.build(same, carry=Path(self.tmp.name) / "release1")
        serve(same)
        pull()
        self.assertEqual(fetched, [])

    def test_clone_over_plain_files(self):
        bare = self.build(Path(self.tmp.name) / "out")
        dest = Path(self.tmp.name) / "clone"
        sh("git", "clone", "-q", bare.as_uri(), str(dest), cwd=self.tmp.name)
        self.assertTrue((dest / "kbve/item/v1/item.proto").is_file())
        self.assertTrue((dest / "SOURCE.md").is_file())

    def test_alternates_answer_empty_rather_than_404(self):
        bare = self.build(Path(self.tmp.name) / "out")
        for name in ("alternates", "http-alternates"):
            self.assertEqual((bare / "objects/info" / name).read_bytes(), b"")
        dest = Path(self.tmp.name) / "clone"
        sh("git", "clone", "-q", bare.as_uri(), str(dest), cwd=self.tmp.name)
        self.assertTrue((dest / "SOURCE.md").is_file())

    def test_history_names_each_files_last_snapshot(self):
        out = Path(self.tmp.name) / "out"
        site = Path(self.tmp.name) / "site"
        bare = self.build(out)
        first = sh("git", "rev-parse", "main", cwd=bare).decode().strip()
        self.write("buf.yaml", "version: v2\n# edit\n")
        self.review()
        bare = self.build(Path(self.tmp.name) / "out2", carry=out)
        second = sh("git", "rev-parse", "main", cwd=bare).decode().strip()
        index = self.m.export(self.entry, bare, site)
        self.assertEqual([h["sha"] for h in index["history"]], [second, first])
        self.assertEqual(index["history"][0]["modified"], 1)
        self.assertGreater(index["history"][1]["added"], 1)
        changed = {f["path"]: f["changed"]["sha"] for f in index["files"]}
        self.assertEqual(changed["buf.yaml"], second)
        self.assertEqual(changed["kbve/item/v1/item.proto"], first)

    def test_archive_is_the_tree_and_reproducible(self):
        import tarfile
        bare = self.build(Path(self.tmp.name) / "out")
        site = Path(self.tmp.name) / "site"
        index = self.m.export(self.entry, bare, site)
        tarball = bare.with_name(index["archive"])
        once = tarball.read_bytes()
        self.m.export(self.entry, bare, site)
        self.assertEqual(tarball.read_bytes(), once)
        with tarfile.open(tarball) as tar:
            names = {m.name: tar.extractfile(m).read() for m in tar.getmembers()}
        tree = {f"proto/{p.relative_to(site / 'kbve/proto').as_posix()}": p.read_bytes()
                for p in (site / "kbve/proto").rglob("*") if p.is_file()}
        self.assertEqual(names, tree)

    def test_site_files_are_the_clone(self):
        bare = self.build(Path(self.tmp.name) / "out")
        site = Path(self.tmp.name) / "site"
        self.write("kbve/stale.proto", 'syntax = "proto3";\n')
        self.review()
        self.m.export(self.entry, self.build(Path(self.tmp.name) / "out"), site)
        self.folder.joinpath("kbve/stale.proto").unlink()
        self.write("kbve/aws.proto", FAKES["aws.proto"])
        self.write("kbve/unread.proto", 'syntax = "proto3";\n')
        self.write("kbve/item/v1/item.proto", 'syntax = "proto3";\n// unread edit\n')
        index = self.m.export(self.entry, self.build(Path(self.tmp.name) / "out"), site)
        dest = Path(self.tmp.name) / "clone"
        sh("git", "clone", "-q", bare.as_uri(), str(dest), cwd=self.tmp.name)
        tree = lambda d: {p.relative_to(d).as_posix(): p.read_bytes()
                          for p in d.rglob("*") if p.is_file() and ".git" not in p.parts}
        exported = tree(site / "kbve/proto")
        self.assertEqual(exported, tree(dest))
        self.assertEqual(sorted(f["path"] for f in index["files"]),
                         sorted(exported, key=str.encode))
        for gone in ("kbve/stale.proto", "kbve/aws.proto", "kbve/unread.proto"):
            self.assertNotIn(gone, exported)
        self.assertNotIn(b"unread edit", exported["kbve/item/v1/item.proto"])
        self.assertEqual(index["head"], sh("git", "rev-parse", "main", cwd=bare).decode().strip())


class GitSourceMatches(Fixture):
    def setUp(self):
        super().setUp()
        sh("git", "init", "-q", cwd=self.root)
        sh("git", "-c", "user.name=t", "-c", "user.email=t@t", "add", "-A", cwd=self.root)
        sh("git", "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "x", cwd=self.root)

    def commit(self):
        sh("git", "add", "-A", cwd=self.root)
        sh("git", "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "y", cwd=self.root)

    def test_both_sources_list_the_same_files(self):
        self.write("kbve/x/y.proto", "message Y {}\n")
        self.commit()
        files = lambda s: [r for r, *_ in s.files(self.entry)]
        self.assertEqual(files(self.m.GitSource("HEAD")), files(self.tree()))

    def test_git_symlink_is_held(self):
        (self.folder / "kbve/link.proto").symlink_to("/etc/passwd")
        self.commit()
        self.assertIn("kbve/link.proto", self.held(self.m.GitSource("HEAD")))

    def test_export_subst_is_not_expanded(self):
        self.write("kbve/sub.proto", "// $Format:%ae$\n")
        self.write(".gitattributes", "* export-subst\n")
        self.commit()
        self.review()
        bare = self.build(Path(self.tmp.name) / "out", self.m.GitSource("HEAD"))
        self.assertNotIn(b"t@t", self.all_object_bytes(bare))


class RealFolder(unittest.TestCase):
    def test_published_folders_screen_clean(self):
        m = load_mirror()
        entries, guard = m.load()
        # Committed content where git is at hand, so another session's unsaved
        # edit in this tree does not decide the result; a checkout without .git
        # or without the git binary is read from disk.
        src = (m.GitSource("HEAD") if shutil.which("git") and (REAL_ROOT / ".git").exists()
               else m.TreeSource("a" * 40, "2026-01-01T00:00:00Z"))
        for e in entries:
            _, held = m.screen(e, src, guard)
            self.assertEqual(held, [], e["repo"])

    @unittest.skipUnless(shutil.which("moon"), "needs moon for affected-task selection")
    def test_published_folder_changes_select_screening_and_tests(self):
        for path, expected in (
            ("schemas/proto/kbve/agent/v1/agent.proto", True),
            ("unreal/KBVEULID/KBVEULID.uplugin", True),
            ("unrelated-example/foo.txt", False),
        ):
            with self.subTest(path=path):
                result = subprocess.run(
                    ["moon", "query", "tasks", "--affected", "--downstream", "deep"],
                    input=path + "\n", cwd=REAL_ROOT, capture_output=True,
                    text=True, check=True, timeout=60,
                )
                tasks = json.loads(result.stdout)["tasks"].get("git-mirror", {})
                self.assertEqual("check" in tasks, expected)
                self.assertEqual("test" in tasks, expected)


if __name__ == "__main__":
    unittest.main()
