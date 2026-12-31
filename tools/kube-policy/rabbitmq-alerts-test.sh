#!/bin/sh
exec sh "$(dirname "$0")/alerts-test.sh" rabbitmq rabbitmq/manifests/rabbitmq-monitoring.yaml
