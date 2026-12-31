#!/bin/bash
# Longhorn's nsmounter enters the kubelet's mount, net and uts namespaces. The
# kubelet's mount namespace has no selinuxfs, so mount.nfs drops context= and
# every RWX volume mounts network_fs_t (#35). This one keeps the net namespace,
# so the NFS client still outlives the plugin, and mounts from the plugin's own
# namespace: its /var/lib/kubelet paths are Bidirectional and reach the host.
set -euo pipefail

CONTEXT=context=system_u:object_r:ephemeral_t:s0

target_pid=1
for status in /host/proc/[0-9]*/status; do
  if grep -qx $'Name:\tkubelet' "$status" 2>/dev/null; then
    target_pid=${status#/host/proc/}
    target_pid=${target_pid%/status}
    break
  fi
done
ns_dir=/host/proc/$target_pid/ns

args=("$@")
if [ "${1:-}" = mount ]; then
  nfs=false
  for ((i = 0; i < ${#args[@]}; i++)); do
    if [ "${args[i]}" = -t ]; then
      case "${args[i + 1]:-}" in nfs | nfs4) nfs=true ;; esac
    fi
  done
  if $nfs; then
    for ((i = 0; i < ${#args[@]}; i++)); do
      if [ "${args[i]}" = -o ] && [[ ${args[i + 1]:-} != *context=* ]]; then
        args[i + 1]="${args[i + 1]},$CONTEXT"
      fi
    done
  fi
fi

exec nsenter --net="$ns_dir/net" --uts="$ns_dir/uts" -- "${args[@]}"
