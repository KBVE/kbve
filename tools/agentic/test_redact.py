import re
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import triage  # noqa: E402
from redact import CUT, KNOWN, OPAQUE, PAIRS, REDACTED, RULES, UNSEEN, redact  # noqa: E402

RUST = Path(__file__).resolve().parents[2] / "services/metrics/src/redact.rs"
ROOT = Path(__file__).resolve().parents[2]

# Made up, and joined to its prefixes here so that no token-shaped text is committed.
KEY = "q7RtX2mBv9KdLw4ZsHc8YpNf3GjUe6TaQb1WxCi5"
# Random keys with few turns: small letters and digits, and letters alone.
FEW_TURNS = ("abqmztkwpx48hvndyrtl93gmcezu57ws", "hvnd48yrtlgm7cez", "qRtXmBvKdLwZsHcYpMfGjUeT")

# Made-up keys that need the letter pairs, or their parts read as one, to be told from words.
RARE = (
    "KDwqTRjxvbLZhgPq",
    "vTq-Zk3_xWd9-Rb7",
    "xK9-dQ2_vB7-mZ4_wT1-pL8_",
    "qzxkvjwpfhgtbdmc",
    "7qkzvx33wmbtrdhp",
    "QZVXKJWPHTBGMDCFRLSN",
)


class Redact(unittest.TestCase):
    def gone(self, text, secret):
        with self.subTest(text=text):
            out = redact(text)
            self.assertNotIn(secret, out)
            self.assertIn(REDACTED, out)
            self.assertEqual(redact(out), out)

    def test_any_space_may_stand_between_a_name_and_its_value(self):
        for name in ("password:", "DEPLOY_TOKEN=", "Authorization:", "bearer", "--token"):
            for space in ("\u00a0", "\u3000"):
                self.gone(f"refused {name}{space}{KEY}", KEY)

    def test_a_key_in_a_url_path_goes_and_the_rest_stays(self):
        self.assertEqual(
            redact(f"(429 Too Many Requests) for url (https://shop.example/api/1/{KEY}/upload/42)"),
            "(429 Too Many Requests) for url (https://shop.example/api/1/[redacted]/upload/42)",
        )
        masked = re.sub("[0-9]+", "N", KEY)
        split = f"{KEY[:14]}-{KEY[14:28]}_{KEY[28:]}"
        for key in (masked, split, KEY.lower(), KEY[:20], "0a1b2c3d" * 4, f"bot123456:{KEY}"):
            self.gone(f"GET /api/{key}/me 500", key)
        for key in FEW_TURNS:
            self.gone(f"GET /api/{key}/me 500", key)

    def test_a_random_query_value_goes_whatever_its_name(self):
        masked = re.sub("[0-9]+", "N", KEY)
        for key in (KEY, masked, "0a1b2c3d" * 4, *FEW_TURNS):
            for name in ("appid", "app_id", "k", "t", "ticket", "state", "hmac", "x[]"):
                self.assertEqual(
                    redact(f"for url (https://h.example/a?{name}={key}&page=2)"),
                    f"for url (https://h.example/a?{name}=[redacted]&page=2)",
                )
                self.gone(f"https://h.example/a?page=2&{name}={key}", key)
            self.gone(f"https://h.example/a?{key}", key)
            self.gone(f"https://h.example/a?ids=1,{key}", key)
            self.gone(rf"https://h.example/a?p=2\u0026k={key}", key)
        self.gone(f"https://h.example/a?k=ab/cd+{KEY}%3D", "ab/cd")

    def test_a_rare_form_of_a_key_in_a_url_goes(self):
        for key in RARE:
            self.gone(f"GET https://h.example/api/{key}/me 500", key)
            self.gone(f"https://h.example/a?v={key}&page=2", key)

    def test_a_short_key_behind_a_prefix_goes(self):
        for key in ("7q8x9b5zkw4t", "7q8x9b5zkw4t2m", "7q8x9b5zkw4t2mc"):
            for prefix in ("key-", "my-app-"):
                self.gone(f"GET https://h.example/api/{prefix}{key}/me", key)
                self.gone(f"https://h.example/a?v={prefix}{key}", key)

    def test_a_random_value_on_the_line_after_its_name_goes(self):
        for text in (
            f"password:\n  {KEY}\nnext",
            f'api_key:\r\n\t- "{KEY}"',
            f"client_secret: |\n  {KEY}",
            f"DEPLOY_TOKEN=\n{KEY}",
        ):
            self.gone(text, KEY)
        words = "failed to read token:\nservices/metrics/src/redact.rs:12 gone"
        self.assertEqual(redact(words), words)

    def test_an_unseen_character_splits_no_key(self):
        for unseen in "\u034f\ufe0f\U000e0100\u3164\u180b":
            with self.subTest(unseen=ascii(unseen)):
                self.assertEqual(
                    redact(f"https://h.example/a/{KEY[:9]}{unseen}{KEY[9:]}/b"),
                    "https://h.example/a/[redacted]/b",
                )
                self.assertEqual(redact(f"gl{unseen}pat-{KEY}"), REDACTED)

    def test_a_hex_key_as_long_as_a_commit_or_a_digest_stays(self):
        """The accepted limit: a commit hash and a digest look the same."""
        for times in (5, 8):
            text = f"https://h.example/a/{'0a1b2c3d' * times}/b"
            self.assertEqual(redact(text), text)

    def test_a_bare_random_string_stays(self):
        """The accepted limit: nothing around it says that it is a credential."""
        for text in (KEY, f"refused {KEY}, retrying", f"trace_id={KEY}"):
            with self.subTest(text=text):
                self.assertEqual(redact(text), text)

    def test_a_login_in_a_url_goes(self):
        for url in (
            "postgres://app:hunter2@db.example:5432/app",
            "https://hunter2@h.example/a",
            "https://u:hunter2/x@h.example/a",
            "registry u:hunter2@h.example",
            "u:hunter2@tcp(db:3306)/app",
        ):
            self.gone(url, "hunter2")

    def test_a_secret_query_parameter_goes_and_the_others_stay(self):
        self.assertEqual(
            redact("https://h.example/a?page=2&api_key=hunter2&sort=up"),
            "https://h.example/a?page=2&api_key=[redacted]&sort=up",
        )
        for name in ("key", "sig", "X-Amz-Signature", "access_token", "private_token", "code"):
            self.gone(f"https://h.example/a?{name}=hunter2", "hunter2")

    def test_an_authorization_value_goes(self):
        for text in (
            "Authorization: Bearer hunter2",
            "Authorization: Basic hunter2=",
            "Authorization: hunter2",
            "Authorization: Custom hunter2hunter2",
            '{"authorization":"Bearer hunter2"}',
            r"{\"authorization\":\"Bearer hunter2\"}",
            '"authorization": ["Bearer hunter2"]',
            "sent bearer hunter2",
            "sent Basic aHVudGVyMg==hunter2",
        ):
            self.gone(text, "hunter2")

    def test_a_value_with_a_secret_name_goes(self):
        for text in (
            "DEPLOY_TOKEN=hunter2",
            "DEPLOY_TOKEN_2 = hunter2",
            "password: hunter2",
            "dbPassword=hunter2",
            "x-api-key: hunter2",
            "auth=hunter2",
            "run --token hunter2",
            "client_secret%3Dhunter2",
            'password: Some("hunter2")',
            r'"password": "a b \" hunter2"',
            r"{\"apiKey\":\"hunter2\"}",
            'tokens: ["a", "hunter2"]',
            "password='it is hunter2'",
        ):
            self.gone(text, "hunter2")

    def test_a_known_token_goes_wherever_it_stands(self):
        for prefix in (
            "glpat-", "ghp_", "github_pat_", "sk-", "sk-ant-", "xoxb-", "npm_", "eyJ", "AIza",
        ):
            self.gone(f"refused {prefix}{KEY}, retrying", KEY)
        upper = KEY[:16].upper()
        self.gone(f"{'AKIA'}{upper} is not active", upper)
        jwt = f"{'eyJ'}{KEY}.{KEY}.{KEY}"
        self.assertEqual(redact(f"bad jwt {jwt} here"), "bad jwt [redacted] here")
        pem = "PRIVATE KEY-----"
        self.gone(f"-----BEGIN RSA {pem}\nhunter2\n-----END RSA {pem}", "hunter2")
        self.gone(f"-----BEGIN {pem} hunter2", "hunter2")

    def test_what_a_person_needs_to_find_the_bug_stays(self):
        commit, digest = "0a1b2c3d4e" * 4, "0a1b2c3d" * 8
        uuid = "3f2504e0-4f89-41d3-9a0c-0305e82c3301"
        for text in (
            f"collecting metrics for {digest[:32]}",
            f"https://github.com/KBVE/kbve/commit/{commit}",
            f"pull registry.example/kbve/metrics:0.2.14@sha256:{digest} failed",
            f"pull https://registry.example/v2/kbve/blobs/sha256:{digest} failed",
            f"/var/lib/kubelet/pods/{uuid}/volumes/kubernetes.io~csi/pvc-{uuid}/mount",
            "at https://kbve.com/_astro/GraphNeighborhood-C7f3xK9d.js:12:3456",
            "pod /api/v1/namespaces/chuckrpg/pods/chuckrpg-6d5f7c9b8d-x2kqp",
            f"/pods/instance-manager-{digest[:32]}/log",
            "/pods/clickhouse-operator-altinity-clickhouse-operator-656f98759tdx2s/log",
            f"/volumes/pvc-{uuid}-e-0/snapshots",
            "https://ghcr.io/v2/k8snetworkplumbingwg/multus-cni/manifests/v4.3.2-thick",
            "https://kbve.com/_astro/ClientRouter-x_Q3-zK9.js",
            "https://h.example/KBVEQuestDBModule/GetCharacterByName?v=NetworkTimeSeriesPoint",
            "/hilfe/Aufnahmefunktion/Anrufsverzeichnis/Alkoholkonzentration",
            "https://h.example/a?q=Netzwerkzugangsdaten-Benutzerkonto-Druckauftrag",
            "2026-12-25T06:57:00.613814Z ERROR kbve::auth::token::store: gone",
            "Unexpected token '<', \"<!DOCTYPE \"... is not valid JSON",
            "https://h.example:8080/@scope/pkg",
            f"https://h.example/a?id={uuid}&commit={commit}&digest=sha256:{digest}",
            "https://h.example/a?start=2026-12-25T06:57:00.613814Z&at=20261225T065700Z",
            "https://h.example/a?redirect=https://kbve.com/arcade/leaderboard&sort=created_at",
            "POST /api/Users/GetPlayerSession?view=MovementComponent",
        ):
            with self.subTest(text=text):
                self.assertEqual(redact(text), text)

    def test_the_filer_knows_the_same_words(self):
        """The rules are written twice, so a prefix or a name added to one is added to both."""
        if not RUST.is_file():
            self.skipTest(f"{RUST.relative_to(ROOT).as_posix()} is not in this tree; the Rust twin is absent")
        rust = RUST.read_text()
        python = "\n".join(rule.pattern for rule in RULES)
        for group in (
            "pat|dt|rtr?|cbt|ptt|ft|imt|agent|oas|soat|ffct|wt",
            "gh[opusr]_|github_pat_|[sr]k_(?:live|test)_|xox[a-z]-|dop_v1_|whsec_",
            "token|secret|passw(?:or)?d|passphrase|pass|pwd|credential|cookie",
            "api|access|private|secret|signing|encryption|service|master|auth|client|account|ssh",
            "key|sig|signature|credential|code|jwt|session|sid|otp|hash",
        ):
            with self.subTest(group=group):
                self.assertIn(group, rust)
                self.assertIn(group, python)
        *whole, after_name = (rule.pattern for rule in OPAQUE)
        after_name = after_name[after_name.index(r"(?:\[redacted") :].replace("{12,}", "{{12,}}")
        for pattern in (*whole, after_name):
            with self.subTest(rule=pattern):
                self.assertIn(pattern, rust)
        joined = re.sub(r'\\\n\s*|",\n\s*r"', "", rust)
        for text in (PAIRS, CUT.pattern, KNOWN.pattern, UNSEEN.pattern):
            with self.subTest(text=text):
                self.assertIn(f'"{text}"', joined)


class Sample(unittest.TestCase):
    def test_a_credential_goes_before_the_cap_and_through_a_colour(self):
        for back in range(20, 60):
            text = f"{'x' * (triage.SAMPLE_MAX - back)} glpat-{KEY}"
            self.assertNotIn("glpat-", triage.sanitize_sample(text))
        for gap in ("`", "\u200b", "\x1b[0m"):
            self.assertNotIn(KEY, triage.sanitize_sample(f"refused gl{gap}pat-{KEY}"))


if __name__ == "__main__":
    unittest.main()
