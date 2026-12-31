#!/bin/sh
# Prints a kubeconfig for the ServiceAccount SA in NS from its token Secret, which never
# expires. Run it with admin credentials and never commit the output. The backup hosts'
# credential is not made here but by install-host.sh. BACKUP_HOST_SERVER, the address of
# the cluster API as the machine that uses the kubeconfig reaches it, has no default.
set -eu
ns=${NS:?the namespace}
secret=${SECRET:?the token Secret}
sa=${SA:?the ServiceAccount}
server=${BACKUP_HOST_SERVER:?the cluster API URL the hosts reach, https://HOST:6443}

token=$(kubectl -n "$ns" get secret "$secret" -o jsonpath='{.data.token}' | base64 -d)
ca=$(kubectl -n "$ns" get secret "$secret" -o jsonpath='{.data.ca\.crt}')
[ -n "$token" ] && [ -n "$ca" ] || { echo "$ns/$secret has no token yet; is the RBAC synced?" >&2; exit 1; }
not_base64() { echo "ca.crt of $ns/$secret did not come back as base64; no kubeconfig was made" >&2; exit 1; }
case $ca in *[!A-Za-z0-9+/=]*) not_base64 ;; esac
[ $((${#ca} % 4)) -eq 0 ] || not_base64

cat <<EOF
apiVersion: v1
kind: Config
clusters:
    - name: kbve
      cluster:
          server: $server
          certificate-authority-data: $ca
users:
    - name: $sa
      user:
          token: $token
contexts:
    - name: $sa
      context:
          cluster: kbve
          user: $sa
          namespace: $ns
current-context: $sa
EOF
