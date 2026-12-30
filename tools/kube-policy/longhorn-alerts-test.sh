#!/bin/sh
exec sh "$(dirname "$0")/alerts-test.sh" longhorn storage/manifests/longhorn-monitoring.yaml
