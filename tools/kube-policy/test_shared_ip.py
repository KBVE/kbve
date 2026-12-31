import tempfile
import unittest
from pathlib import Path

from shared_ip import problems, read


def service(name, key, policy=None):
    spec = {"type": "LoadBalancer"}
    if policy:
        spec["externalTrafficPolicy"] = policy
    return {
        "kind": "Service",
        "metadata": {"name": name, "namespace": "ns", "annotations": {"lbipam.cilium.io/sharing-key": key}},
        "spec": spec,
    }


def envoy_proxy(name, key, policy=None):
    svc = {"type": "LoadBalancer", "annotations": {"lbipam.cilium.io/sharing-key": key}}
    if policy:
        svc["externalTrafficPolicy"] = policy
    return {
        "kind": "EnvoyProxy",
        "metadata": {"name": name, "namespace": "ns"},
        "spec": {"provider": {"kubernetes": {"envoyService": svc}}},
    }


def check(*docs):
    return problems(("f.yaml", d) for d in docs)


class SharedIp(unittest.TestCase):
    def test_a_group_that_agrees_passes(self):
        self.assertEqual(check(service("a", "k", "Cluster"), envoy_proxy("b", "k", "Cluster")), [])

    def test_one_service_switched_to_local_alone_fails(self):
        found = check(service("a", "k", "Cluster"), service("b", "k", "Local"))
        self.assertEqual(len(found), 1)
        self.assertIn("mixes", found[0])

    def test_a_shared_service_left_on_the_default_fails(self):
        found = check(service("a", "k", "Cluster"), service("b", "k"))
        self.assertEqual(len(found), 1)
        self.assertIn("without stating", found[0])

    def test_an_envoy_proxy_on_its_local_default_fails(self):
        self.assertEqual(len(check(service("a", "k", "Cluster"), envoy_proxy("b", "k"))), 1)

    def test_separate_keys_may_differ(self):
        self.assertEqual(check(service("a", "k1", "Cluster"), service("b", "k2", "Local")), [])

    def test_unshared_and_non_lb_services_are_ignored(self):
        plain = {"kind": "Service", "metadata": {"name": "c"}, "spec": {"type": "ClusterIP"}}
        lone = service("d", "k", "Local")
        del lone["metadata"]["annotations"]
        self.assertEqual(check(plain, lone, service("a", "k", "Cluster")), [])

    def test_a_manifest_that_does_not_parse_is_reported(self):
        with tempfile.TemporaryDirectory() as root:
            Path(root, "bad.yaml").write_text("kind: Service\nmetadata: [unclosed\n")
            Path(root, "good.yaml").write_text("kind: Service\nmetadata: {name: a}\n")
            errors = []
            docs = list(read(root, errors))
        self.assertEqual(len(docs), 1)
        self.assertEqual(len(errors), 1)
        self.assertIn("bad.yaml", errors[0])


if __name__ == "__main__":
    unittest.main()
