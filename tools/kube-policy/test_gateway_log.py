import unittest

from gateway_log import CONTROLLER, problems

SAFE = "%REQ_WITHOUT_QUERY(X-ENVOY-ORIGINAL-PATH?:PATH)%"


def log(value=SAFE, sink="File"):
    return {"accessLog": {"settings": [{"format": {"type": "JSON", "json": {"path": value}}, "sinks": [{"type": sink}]}]}}


def proxy(name="base", telemetry=None, merge=None):
    spec = {}
    if telemetry is not None:
        spec["telemetry"] = telemetry
    if merge:
        spec["mergeType"] = merge
    return {"kind": "EnvoyProxy", "metadata": {"name": name}, "spec": spec}


def gateway_class(ref="base"):
    return {"kind": "GatewayClass", "metadata": {"name": "c"}, "spec": {"controllerName": CONTROLLER, "parametersRef": {"name": ref}}}


def check(*docs):
    return problems(("f.yaml", d) for d in docs)


class GatewayLog(unittest.TestCase):
    def one(self, text, *docs):
        found = check(*docs)
        self.assertEqual(len(found), 1, found)
        self.assertIn(text, found[0])

    def test_a_class_format_without_the_query_passes(self):
        self.assertEqual(check(gateway_class(), proxy(telemetry=log())), [])

    def test_a_proxy_that_merges_over_the_class_passes(self):
        self.assertEqual(check(gateway_class(), proxy(telemetry=log()), proxy("edge", merge="StrategicMerge")), [])

    def test_a_proxy_that_replaces_the_class_fails(self):
        self.one("set mergeType", gateway_class(), proxy(telemetry=log()), proxy("edge"))

    def test_a_merging_proxy_may_not_bring_an_unsafe_format(self):
        edge = proxy("edge", log("%REQ(:PATH)%"), "StrategicMerge")
        self.one("not on the safe list", gateway_class(), proxy(telemetry=log()), edge)

    def test_the_default_format_fails(self):
        self.one("default format", gateway_class(), proxy())
        self.one("default format", gateway_class(), proxy(telemetry={"accessLog": {"settings": [{"sinks": []}]}}))

    def test_a_class_without_a_proxy_fails(self):
        self.one("names no EnvoyProxy", gateway_class("gone"))

    def test_no_class_fails(self):
        self.one("no Envoy Gateway GatewayClass", proxy("edge", merge="StrategicMerge"))

    def test_unsafe_operators_fail(self):
        for value in (
            "%REQ(X-ENVOY-ORIGINAL-PATH?:PATH)%",
            "%REQ(:path):40%",
            "%REQ(REFERER)%",
            "%REQ(AUTHORIZATION)%",
            "%REQ(COOKIE)%",
            "%REQ_WITHOUT_QUERY(AUTHORIZATION)%",
            "%RESP(LOCATION)%",
            "%PATH(WQ)%",
            "%QUERY_PARAM(x)%",
            "%METHOD",
        ):
            with self.subTest(value):
                self.one("not on the safe list", gateway_class(), proxy(telemetry=log(value)))

    def test_an_als_sink_fails(self):
        self.one("ALS", gateway_class(), proxy(telemetry=log(sink="ALS")))

    def test_a_disabled_log_passes(self):
        self.assertEqual(check(gateway_class(), proxy(telemetry={"accessLog": {"disable": True}})), [])


if __name__ == "__main__":
    unittest.main()
