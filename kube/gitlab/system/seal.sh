#!/usr/bin/env bash
#
# Seal a GitLab credential into kube/gitlab/system/manifests/.
#
# Secrets minted at gitlab.com have no upstream inside the cluster, so they enter
# git as SealedSecrets rather than through ESO. This wraps the kubectl | kubeseal
# pipeline so that the plaintext never reaches argv, the shell history, or a file
# on disk: it is read from a terminal prompt with echo off and handed to kubectl
# on a file descriptor.
#
# Requires kubectl pointed at the target cluster -- kubeseal fetches the
# controller's public certificate over the API, so this does not work offline.
# Sealing is one-way and the output is safe to commit; re-running overwrites.
#
#   ./seal.sh runner-token          GitLab Runner authentication token (glrt-...)
#   ./seal.sh deploy-runner-token   The same, for the protected deploy runner
#   ./seal.sh windows-runner-token  The same, for the windows-builder VM
#   ./seal.sh registry              Deploy token, as a docker pull credential
#   ./seal.sh push-token            Repository write credential, for CI commits
#   ./seal.sh repo-read             Deploy token that can clone the repository
#   ./seal.sh api-read              Project token that reads issues, for CI feeds
#   ./seal.sh agent-worker          Developer project token for worker agents (AGENTS.md roles)
#   ./seal.sh agent-reviewer        Maintainer project token for the reviewer agent
#   ./seal.sh discordsh             Reporter project token discord.sh posts issue comments with
#   ./seal.sh schedules             Maintainer project token dashboard-proxy plays pipeline schedules with
#
# Values come from the repo's .env when it defines the matching key, and from a
# terminal prompt otherwise:
#
#   runner-token   GITLAB_RUNNER_TOKEN
#   registry       GITLAB_DEPLOY_USER, GITLAB_DEPLOY_TOKEN
#   push-token     GITLAB_PUSH_TOKEN, else GITLAB_ENV
#
# For runner-token there is a third path: when GITLAB_RUNNER_TOKEN is absent but
# GITLAB_ENV holds a personal access token with create_runner scope, the runner
# is created through the API and the glrt- it returns is sealed directly. That
# token is shown exactly once, by that response, so minting and sealing have to
# happen in one process -- which is also why it never reaches a terminal, a log
# or .env.
#
# .env is gitignored and untracked, which is what makes it usable here. Sealing
# is still the thing that gets a value into the cluster -- .env is a convenience
# for whoever holds the credential already, not a second store.
#
set -euo pipefail

CONTROLLER_NAME=sealed-secrets-controller
CONTROLLER_NS=kube-system
TARGET_NS=gitlab-system
REGISTRY=registry.gitlab.com

GITLAB_API=https://gitlab.com/api/v4
PROJECT_PATH=kbve/workspace
RUNNER_DESCRIPTION='kbve-workspace-k8s (arc-runners)'
RUNNER_TAGS=kbve-k8s
DEPLOY_RUNNER_DESCRIPTION='kbve-workspace-k8s-deploy (arc-runners)'
DEPLOY_RUNNER_TAGS=kbve-k8s-deploy
WINDOWS_RUNNER_DESCRIPTION='windows-builder (angelscript kubevirt VM)'
WINDOWS_RUNNER_TAGS=windows,ue5

SELF_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MANIFESTS="$SELF_DIR/manifests"
ENV_FILE="$(git -C "$SELF_DIR" rev-parse --show-toplevel 2>/dev/null || printf '%s' "$SELF_DIR/../../..")/.env"

die() { printf 'seal.sh: %s\n' "$*" >&2; exit 1; }

for bin in kubectl kubeseal; do
	command -v "$bin" >/dev/null || die "$bin not on PATH"
done

# `kubectl create secret --from-file` takes a path, and a path means the value
# touches the filesystem. Passing /dev/fd/N instead keeps it in a pipe: the
# plaintext lives in this process and the kubectl child, and nowhere else. The
# writer is `printf '%s'` rather than a here-string, because a here-string appends
# a newline and that newline would be sealed into the value.
seal() {
	local name=$1 outfile=$2
	shift 2
	kubectl create secret "$@" \
		--namespace "$TARGET_NS" \
		--dry-run=client -o yaml \
	| kubeseal \
		--controller-name "$CONTROLLER_NAME" \
		--controller-namespace "$CONTROLLER_NS" \
		--format yaml \
	> "$MANIFESTS/$outfile"
	printf 'sealed %s -> manifests/%s\n' "$name" "$outfile"
	printf 'add it to manifests/kustomization.yaml, then commit.\n'
}

# Read a secret from the terminal with echo off. Reads /dev/tty rather than
# stdin so that piping into this script cannot silently substitute a value.
prompt() {
	local __var=$1 __label=$2 __value
	printf '%s: ' "$__label" > /dev/tty
	IFS= read -rs __value < /dev/tty
	printf '\n' > /dev/tty
	[[ -n $__value ]] || die "$__label was empty"
	printf -v "$__var" '%s' "$__value"
}

# Pull one key out of .env WITHOUT sourcing it. `source` on a file of credentials
# executes whatever is in it, which is a large amount of trust to extend to a
# file whose whole job is to be edited by hand and pasted into.
#
# Handles `KEY=v`, `export KEY=v`, one layer of surrounding quotes, and a CRLF
# line ending. Anything fancier than that is a sign the value should be typed at
# the prompt instead.
from_env() {
	local __var=$1 __key=$2 __line __value
	[[ -f $ENV_FILE ]] || return 1
	__line=$(grep -m1 -E "^[[:space:]]*(export[[:space:]]+)?${__key}=" "$ENV_FILE") || return 1
	__value=${__line#*=}
	__value=${__value%$'\r'}
	if [[ ${#__value} -ge 2 ]]; then
		case $__value in
		'"'*'"' | "'"*"'") __value=${__value:1:${#__value}-2} ;;
		esac
	fi
	[[ -n $__value ]] || return 1
	printf -v "$__var" '%s' "$__value"
}

# .env when it has the key, terminal when it does not. The message names the key
# and the file, never the value.
obtain() {
	local __var=$1 __key=$2 __label=$3
	if from_env "$__var" "$__key"; then
		printf 'read %s from %s\n' "$__key" "$ENV_FILE" >&2
		return 0
	fi
	prompt "$__var" "$__label"
}

# Create a project runner at gitlab.com and hand back its authentication token.
#
# The PAT goes to curl through --config on a file descriptor rather than through
# -H, for the same reason the registry case builds its own dockerconfigjson: a
# header on the command line is in argv, and argv is readable from ps.
#
# Creates a NEW runner object every call. The caller guards against that by
# refusing to overwrite an existing sealed file.
mint_runner_token() {
	local __var=$1 __description=$2 __tags=$3 __untagged=$4 __access=$5 __pat __project __token
	from_env __pat GITLAB_ENV || return 1
	command -v curl >/dev/null || die 'curl not on PATH'
	printf 'no GITLAB_RUNNER_TOKEN; minting one with GITLAB_ENV\n' >&2

	__project=$(curl -sS --fail --max-time 30 \
		--config /dev/fd/3 \
		"$GITLAB_API/projects/${PROJECT_PATH//\//%2F}" \
		3< <(printf 'header = "PRIVATE-TOKEN: %s"\n' "$__pat") \
		| python3 -c 'import sys,json; print(json.load(sys.stdin)["id"])') \
		|| die "could not resolve $PROJECT_PATH -- check GITLAB_ENV is valid and has api or read_api scope"
	printf 'project %s is id %s\n' "$PROJECT_PATH" "$__project" >&2

	__token=$(curl -sS --fail --max-time 30 -X POST \
		--config /dev/fd/3 \
		--data-urlencode "runner_type=project_type" \
		--data-urlencode "project_id=$__project" \
		--data-urlencode "description=$__description" \
		--data-urlencode "tag_list=$__tags" \
		--data-urlencode "run_untagged=$__untagged" \
		--data-urlencode "access_level=$__access" \
		"$GITLAB_API/user/runners" \
		3< <(printf 'header = "PRIVATE-TOKEN: %s"\n' "$__pat") \
		| python3 -c 'import sys,json; d=json.load(sys.stdin); print(d["id"], d["token"])') \
		|| die 'runner creation failed -- GITLAB_ENV needs create_runner scope'

	printf 'created runner id %s (tags: %s, untagged: %s, %s)\n' "${__token%% *}" "$__tags" "$__untagged" "$__access" >&2
	printf -v "$__var" '%s' "${__token#* }"
}

# Create a project deploy token at gitlab.com with one scope, and hand back its
# username and token.
#
# Narrower than any personal access token by construction: a deploy token cannot
# call the API, cannot read the repository unless asked to, and is bound to this
# one project. That matters because the secret this becomes is mounted into every
# namespace whose pods pull an image -- discordsh-bot among them, which takes
# Discord input and runs Windmill scripts. Whatever reads a file in that pod gets
# this credential, so the credential should be worth as little as possible.
#
# Same argv discipline as mint_runner_token: the PAT reaches curl through
# --config on a file descriptor, never as -H, because argv is readable from ps.
mint_deploy_token() {
	local __user_var=$1 __token_var=$2 __prefix=$3 __scope=$4 __pat __project __pair
	from_env __pat GITLAB_ENV || return 1
	command -v curl >/dev/null || die 'curl not on PATH'
	printf 'minting a %s deploy token with GITLAB_ENV\n' "$__scope" >&2

	__project=$(curl -sS --fail --max-time 30 \
		--config /dev/fd/3 \
		"$GITLAB_API/projects/${PROJECT_PATH//\//%2F}" \
		3< <(printf 'header = "PRIVATE-TOKEN: %s"\n' "$__pat") \
		| python3 -c 'import sys,json; print(json.load(sys.stdin)["id"])') \
		|| die "could not resolve $PROJECT_PATH -- check GITLAB_ENV is valid and has api scope"

	# Named with the date because deploy tokens cannot be rotated in place: a
	# replacement is a new token, and the old one is revoked by hand afterwards.
	# A name that says when it was cut is what makes that safe to do.
	__pair=$(curl -sS --fail --max-time 30 -X POST \
		--config /dev/fd/3 \
		--data-urlencode "name=$__prefix-$(date +%Y%m%d)" \
		--data-urlencode "scopes[]=$__scope" \
		"$GITLAB_API/projects/$__project/deploy_tokens" \
		3< <(printf 'header = "PRIVATE-TOKEN: %s"\n' "$__pat") \
		| python3 -c 'import sys,json; d=json.load(sys.stdin); print(d["username"], d["token"])') \
		|| die 'deploy token creation failed -- GITLAB_ENV needs api scope'

	printf -v "$__user_var" '%s' "${__pair%% *}"
	printf -v "$__token_var" '%s' "${__pair#* }"
	printf 'created deploy token %s (%s, project-scoped)\n' "${__pair%% *}" "$__scope" >&2
}

# Prove a repository credential can clone before it is sealed. The credential
# goes to git through GIT_CONFIG_* in the environment rather than -c, which would
# put it in argv.
verify_repo_read() {
	local __user=$1 __token=$2
	GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=http.extraHeader \
		GIT_CONFIG_VALUE_0="Authorization: Basic $(printf '%s:%s' "$__user" "$__token" | base64 | tr -d '\n')" \
		GIT_TERMINAL_PROMPT=0 \
		git ls-remote --exit-code "https://gitlab.com/$PROJECT_PATH.git" refs/heads/main >/dev/null \
		|| die "$__user cannot read $PROJECT_PATH -- not sealing it"
	printf 'verified: %s can read %s\n' "$__user" "$PROJECT_PATH" >&2
}

# Prove a registry credential can actually pull before it replaces one that
# works. Without this the failure lands at the next image pull, in a kubelet, at
# whatever hour a pod happens to restart -- a long way from the thing that
# caused it.
verify_registry_pull() {
	local __user=$1 __token=$2 __repo=$3 __jwt
	command -v curl >/dev/null || return 0
	__jwt=$(curl -sS --fail --max-time 30 \
		--config /dev/fd/3 \
		"https://gitlab.com/jwt/auth?service=container_registry&scope=repository:$__repo:pull" \
		3< <(printf 'user = "%s:%s"\n' "$__user" "$__token") \
		| python3 -c 'import sys,json; print(json.load(sys.stdin).get("token",""))') \
		|| die "registry auth failed for $__user -- not sealing a credential that cannot authenticate"
	[[ -n $__jwt ]] || die "registry returned no token for $__user -- not sealing it"

	curl -sS --fail --max-time 30 -o /dev/null \
		--config /dev/fd/3 \
		-H 'Accept: application/vnd.docker.distribution.manifest.v2+json' \
		"https://$REGISTRY/v2/$__repo/manifests/latest" \
		3< <(printf 'header = "Authorization: Bearer %s"\n' "$__jwt") \
		|| die "credential authenticated but could not read $__repo -- not sealing it"
	printf 'verified: %s can pull %s\n' "$__user" "$__repo" >&2
}

case "${1:-}" in
runner-token)
	# The chart projects both `runner-token` and `runner-registration-token` out
	# of the secret it is pointed at, and a projected volume wedges the pod when
	# a listed key is absent. Only the authentication token is a secret, so the
	# registration key is emitted as a literal empty string by the ExternalSecret
	# template in kube/gitlab/runners rather than being sealed here.
	# Minting creates a runner upstream, so never do it on top of a sealed file
	# that already exists -- that would orphan the runner the cluster is using.
	if [[ -f $MANIFESTS/sealed-gitlab-runner-token.yaml && ${FORCE:-} != 1 ]]; then
		die 'manifests/sealed-gitlab-runner-token.yaml exists; re-run with FORCE=1 to replace it (and delete the old runner in GitLab)'
	fi

	if ! from_env TOKEN GITLAB_RUNNER_TOKEN; then
		mint_runner_token TOKEN "$RUNNER_DESCRIPTION" "$RUNNER_TAGS" true not_protected \
			|| prompt TOKEN 'GitLab Runner authentication token (glrt-...)'
	fi
	[[ $TOKEN == glrt-* ]] || die 'expected a glrt- authentication token; registration tokens (GR1348941...) are the old flow and this chart does not use one'
	seal 'runner token' sealed-gitlab-runner-token.yaml \
		generic gitlab-runner-token \
		--from-file=runner-token=/dev/fd/3 \
		3< <(printf '%s' "$TOKEN")
	;;
deploy-runner-token)
	# ref_protected is the whole point of this runner: GitLab only hands it jobs
	# from protected branches, so a credential bound to its service account is
	# out of reach of any branch or merge request pipeline. Never minted from a
	# pasted token, because a pasted one may not have been created protected.
	if [[ -f $MANIFESTS/sealed-gitlab-runner-deploy-token.yaml && ${FORCE:-} != 1 ]]; then
		die 'manifests/sealed-gitlab-runner-deploy-token.yaml exists; re-run with FORCE=1 to replace it (and delete the old runner in GitLab)'
	fi
	mint_runner_token TOKEN "$DEPLOY_RUNNER_DESCRIPTION" "$DEPLOY_RUNNER_TAGS" false ref_protected \
		|| die 'deploy runner needs GITLAB_ENV with create_runner scope'
	[[ $TOKEN == glrt-* ]] || die 'expected a glrt- authentication token'
	seal 'deploy runner token' sealed-gitlab-runner-deploy-token.yaml \
		generic gitlab-runner-deploy-token \
		--from-file=runner-token=/dev/fd/3 \
		3< <(printf '%s' "$TOKEN")
	;;
windows-runner-token)
	# Protected for the same reason as the deploy runner: the VM is started by a
	# job on that runner, so only protected refs can bring it up, and a branch
	# pipeline must not be able to queue work on a machine it cannot start.
	if [[ -f $MANIFESTS/sealed-gitlab-runner-windows-token.yaml && ${FORCE:-} != 1 ]]; then
		die 'manifests/sealed-gitlab-runner-windows-token.yaml exists; re-run with FORCE=1 to replace it (and delete the old runner in GitLab)'
	fi
	mint_runner_token TOKEN "$WINDOWS_RUNNER_DESCRIPTION" "$WINDOWS_RUNNER_TAGS" false ref_protected \
		|| die 'windows runner needs GITLAB_ENV with create_runner scope'
	[[ $TOKEN == glrt-* ]] || die 'expected a glrt- authentication token'
	seal 'windows runner token' sealed-gitlab-runner-windows-token.yaml \
		generic gitlab-runner-windows-token \
		--from-file=runner-token=/dev/fd/3 \
		3< <(printf '%s' "$TOKEN")
	;;
registry)
	# A dockerconfigjson secret, so that the kubelet in every app namespace can
	# pull from registry.gitlab.com. The deploy token wants read_registry scope
	# and nothing else -- CI pushes with the job token, which GitLab injects on
	# its own, so this credential never needs write.
	#
	# GITLAB_ARGO is the fallback and not the preference. It already carries
	# read_registry, so it pulls today with nothing to mint, which is why it is
	# here -- but it is a personal access token, and it also carries read_api and
	# read_repository over everything the account can see. This secret gets
	# mounted into every app namespace that pulls an image, so that whole scope
	# is what a compromise in any one of those namespaces walks away with, rather
	# than read access to one project's images. Replace it with a deploy token by
	# putting the pair in .env and re-running; nothing downstream changes, because
	# the secret name and its contents' shape are the same either way.
	if from_env DEPLOY_USER GITLAB_DEPLOY_USER && from_env TOKEN GITLAB_DEPLOY_TOKEN; then
		printf 'read GITLAB_DEPLOY_USER/GITLAB_DEPLOY_TOKEN from %s\n' "$ENV_FILE" >&2
	elif mint_deploy_token DEPLOY_USER TOKEN cluster-pull read_registry; then
		:
	elif from_env TOKEN GITLAB_ARGO; then
		# The username that goes with a PAT is the account's own, so it is
		# resolved from the API rather than guessed or hardcoded -- a wrong
		# username fails at pull time in the kubelet, which is a long way from
		# here to debug.
		command -v curl >/dev/null || die 'curl not on PATH'
		printf 'no deploy token; falling back to GITLAB_ARGO (broader scope -- see the comment above)\n' >&2
		DEPLOY_USER=$(curl -sS --fail --max-time 30 \
			--config /dev/fd/3 \
			"$GITLAB_API/user" \
			3< <(printf 'header = "PRIVATE-TOKEN: %s"\n' "$TOKEN") \
			| python3 -c 'import sys,json; print(json.load(sys.stdin)["username"])') \
			|| die 'could not resolve the GITLAB_ARGO account -- check the token is valid and has read_user'
		printf 'registry user is %s\n' "$DEPLOY_USER" >&2
	else
		obtain DEPLOY_USER GITLAB_DEPLOY_USER 'Deploy token username'
		obtain TOKEN GITLAB_DEPLOY_TOKEN 'Deploy token'
	fi

	# Built by hand rather than with `kubectl create secret docker-registry`,
	# which takes the password as --docker-password and so puts it in argv,
	# where any other process on the host can read it out of ps.
	# Checked before sealing, not after: this replaces a credential that is
	# currently working for every pulling namespace.
	verify_registry_pull "$DEPLOY_USER" "$TOKEN" "$PROJECT_PATH/discordsh-bot"

	AUTH=$(printf '%s:%s' "$DEPLOY_USER" "$TOKEN" | base64 | tr -d '\n')
	DOCKERCONFIG=$(printf '{"auths":{"%s":{"username":"%s","password":"%s","auth":"%s"}}}' \
		"$REGISTRY" "$DEPLOY_USER" "$TOKEN" "$AUTH")

	seal 'registry credential' sealed-gitlab-registry.yaml \
		generic gitlab-registry \
		--type=kubernetes.io/dockerconfigjson \
		--from-file=.dockerconfigjson=/dev/fd/3 \
		3< <(printf '%s' "$DOCKERCONFIG")
	;;
push-token)
	# Repository write access, for the CI job that commits a manifest back after
	# an image publishes. CI_JOB_TOKEN cannot do this -- GitLab does not grant it
	# write on the repository -- so the credential has to come from somewhere,
	# and this keeps it out of GitLab's CI variable store: sealed here, delivered
	# by ESO into gitlab-ci, mounted into job pods by the runner.
	#
	# That placement is the tradeoff to understand. A protected CI variable is
	# scoped by branch, so a branch pipeline never sees it. This is scoped by
	# runner: config.toml is runner-wide and the kubernetes executor has no
	# per-job secret injection, so every job pod this runner starts carries it,
	# on any branch. What it buys instead is one store for the value, one place
	# to rotate it, and nothing durable held on the GitLab side.
	#
	# GITLAB_ENV is the fallback because it already has write_repository. It also
	# has api, manage_runner and k8s_proxy -- the whole account and a cluster
	# proxy -- which is far more than committing a manifest needs. A project
	# access token scoped to write_repository alone, in GITLAB_PUSH_TOKEN,
	# replaces it with no other change.
	if from_env TOKEN GITLAB_PUSH_TOKEN; then
		printf 'read GITLAB_PUSH_TOKEN from %s\n' "$ENV_FILE" >&2
	elif from_env TOKEN GITLAB_ENV; then
		printf 'no GITLAB_PUSH_TOKEN; falling back to GITLAB_ENV (whole-account scope -- see the comment above)\n' >&2
	else
		prompt TOKEN 'Repository write token'
	fi

	# Keyed as the variable name the job expects, so the runner can project the
	# whole secret with envFrom and nothing has to restate the mapping.
	seal 'push token' sealed-gitlab-push-token.yaml \
		generic gitlab-push-token \
		--from-file=GITLAB_PUSH_TOKEN=/dev/fd/3 \
		3< <(printf '%s' "$TOKEN")
	;;
repo-read)
	# Clone access for in-cluster jobs that read the source -- services/graph's
	# builder first. read_repository and nothing else: no API, no registry, no
	# write, this one project. Username and token are sealed together because a
	# deploy token authenticates as its own gitlab+deploy-token-N user, not as
	# oauth2, and a consumer handed only the token would have to guess it.
	#
	# Minting creates a token upstream, so an existing sealed file is never
	# overwritten without FORCE=1 -- revoke the old token in GitLab afterwards.
	if [[ -f $MANIFESTS/sealed-gitlab-repo-read-token.yaml && ${FORCE:-} != 1 ]]; then
		die 'manifests/sealed-gitlab-repo-read-token.yaml exists; re-run with FORCE=1 to replace it (and revoke the old deploy token)'
	fi
	mint_deploy_token DEPLOY_USER TOKEN repo-read read_repository \
		|| die 'repo-read needs GITLAB_ENV with api scope'
	verify_repo_read "$DEPLOY_USER" "$TOKEN"
	seal 'repository read token' sealed-gitlab-repo-read-token.yaml \
		generic gitlab-repo-read-token \
		--from-file=username=/dev/fd/3 \
		--from-file=token=/dev/fd/4 \
		3< <(printf '%s' "$DEPLOY_USER") \
		4< <(printf '%s' "$TOKEN")
	;;
api-read)
	# read_api on this project, for CI jobs that list issues and merge requests
	# (dashboard-feeds' kanban). CI_JOB_TOKEN cannot list them, and ci-push has
	# write_repository only. Reporter, because a Guest on a private project
	# cannot list merge requests; it also sees confidential issues, which the
	# feed drops before anything is published.
	#
	# Minted and sealed in one process and never written to .env: renewing it is
	# minting another, so there is nothing a stored copy would be needed for.
	if [[ -f $MANIFESTS/sealed-gitlab-api-read-token.yaml && ${FORCE:-} != 1 ]]; then
		die 'manifests/sealed-gitlab-api-read-token.yaml exists; re-run with FORCE=1 to replace it (and revoke the old project token)'
	fi
	from_env PAT GITLAB_ENV || die 'api-read needs GITLAB_ENV with api scope'
	command -v curl >/dev/null || die 'curl not on PATH'
	PROJECT=$(curl -sS --fail --max-time 30 \
		--config /dev/fd/3 \
		"$GITLAB_API/projects/${PROJECT_PATH//\//%2F}" \
		3< <(printf 'header = "PRIVATE-TOKEN: %s"\n' "$PAT") \
		| python3 -c 'import sys,json; print(json.load(sys.stdin)["id"])') \
		|| die "could not resolve $PROJECT_PATH -- check GITLAB_ENV"
	EXPIRES=$(python3 -c 'import datetime; print(datetime.date.today() + datetime.timedelta(days=364))')
	PAIR=$(curl -sS --fail --max-time 30 -X POST \
		--config /dev/fd/3 \
		--data-urlencode "name=ci-api-read-$(date +%Y%m%d)" \
		--data-urlencode "scopes[]=read_api" \
		--data-urlencode "access_level=20" \
		--data-urlencode "expires_at=$EXPIRES" \
		"$GITLAB_API/projects/$PROJECT/access_tokens" \
		3< <(printf 'header = "PRIVATE-TOKEN: %s"\n' "$PAT") \
		| python3 -c 'import sys,json; d=json.load(sys.stdin); print(d["id"], d["token"])') \
		|| die 'project token creation failed -- GITLAB_ENV needs api scope and Maintainer on the project'
	TOKEN=${PAIR#* }
	printf 'created project token id %s (read_api, Reporter, expires %s)\n' "${PAIR%% *}" "$EXPIRES" >&2
	curl -sS --fail --max-time 30 -o /dev/null \
		--config /dev/fd/3 \
		"$GITLAB_API/projects/$PROJECT/issues?per_page=1" \
		3< <(printf 'header = "PRIVATE-TOKEN: %s"\n' "$TOKEN") \
		|| die "project token ${PAIR%% *} cannot list issues -- not sealing it; revoke it in GitLab"
	printf 'verified: the token lists issues\n' >&2
	# Not GITLAB_TOKEN: glab and publish-assets.sh read that name, and the runner
	# projects this into every job pod.
	seal 'api read token' sealed-gitlab-api-read-token.yaml \
		generic gitlab-api-read-token \
		--from-file=GITLAB_READ_TOKEN=/dev/fd/3 \
		3< <(printf '%s' "$TOKEN")
	;;
agent-worker | agent-reviewer)
	# Minted and sealed in one process, like api-read. Developer cannot reach
	# protected main; Maintainer can merge to it.
	ROLE=${1#agent-}
	OUT=sealed-gitlab-$1-token.yaml
	if [[ -f $MANIFESTS/$OUT && ${FORCE:-} != 1 ]]; then
		die "manifests/$OUT exists; re-run with FORCE=1 to replace it (and revoke the old project token)"
	fi
	LEVEL=$([[ $ROLE == worker ]] && echo 30 || echo 40)
	from_env PAT GITLAB_ENV || die "$1 needs GITLAB_ENV with api scope"
	command -v curl >/dev/null || die 'curl not on PATH'
	EXPIRES=$(python3 -c 'import datetime; print(datetime.date.today() + datetime.timedelta(days=364))')
	PAIR=$(curl -sS --fail --max-time 30 -X POST \
		--config /dev/fd/3 \
		--data-urlencode "name=$1" \
		--data-urlencode "scopes[]=api" \
		--data-urlencode "scopes[]=write_repository" \
		--data-urlencode "access_level=$LEVEL" \
		--data-urlencode "expires_at=$EXPIRES" \
		"$GITLAB_API/projects/${PROJECT_PATH//\//%2F}/access_tokens" \
		3< <(printf 'header = "PRIVATE-TOKEN: %s"\n' "$PAT") \
		| python3 -c 'import sys,json; d=json.load(sys.stdin); print(d["id"], d["token"])') \
		|| die 'project token creation failed -- GITLAB_ENV needs api scope and Maintainer on the project'
	TOKEN=${PAIR#* }
	printf 'created project token id %s (%s, level %s, expires %s)\n' "${PAIR%% *}" "$1" "$LEVEL" "$EXPIRES" >&2
	# Keyed GITLAB_TOKEN so a consumer's envFrom hands it straight to glab.
	seal "$1 token" "$OUT" \
		generic "gitlab-$1-token" \
		--from-file=GITLAB_TOKEN=/dev/fd/3 \
		3< <(printf '%s' "$TOKEN")
	;;
discordsh)
	# Reporter: comments on issues and reads them, cannot push or merge.
	OUT=sealed-gitlab-discordsh-token.yaml
	if [[ -f $MANIFESTS/$OUT && ${FORCE:-} != 1 ]]; then
		die "manifests/$OUT exists; re-run with FORCE=1 to replace it (and revoke the old project token)"
	fi
	from_env PAT GITLAB_ENV || die 'discordsh needs GITLAB_ENV with api scope'
	command -v curl >/dev/null || die 'curl not on PATH'
	EXPIRES=$(python3 -c 'import datetime; print(datetime.date.today() + datetime.timedelta(days=364))')
	PAIR=$(curl -sS --fail --max-time 30 -X POST \
		--config /dev/fd/3 \
		--data-urlencode "name=discordsh" \
		--data-urlencode "scopes[]=api" \
		--data-urlencode "access_level=20" \
		--data-urlencode "expires_at=$EXPIRES" \
		"$GITLAB_API/projects/${PROJECT_PATH//\//%2F}/access_tokens" \
		3< <(printf 'header = "PRIVATE-TOKEN: %s"\n' "$PAT") \
		| python3 -c 'import sys,json; d=json.load(sys.stdin); print(d["id"], d["token"])') \
		|| die 'project token creation failed -- GITLAB_ENV needs api scope and Maintainer on the project'
	TOKEN=${PAIR#* }
	printf 'created project token id %s (discordsh, Reporter, expires %s)\n' "${PAIR%% *}" "$EXPIRES" >&2
	curl -sS --fail --max-time 30 -o /dev/null \
		--config /dev/fd/3 \
		"$GITLAB_API/projects/${PROJECT_PATH//\//%2F}/issues?per_page=1" \
		3< <(printf 'header = "PRIVATE-TOKEN: %s"\n' "$TOKEN") \
		|| die "project token ${PAIR%% *} cannot list issues -- not sealing it; revoke it in GitLab"
	printf 'verified: the token lists issues\n' >&2
	seal 'discordsh token' "$OUT" \
		generic gitlab-discordsh-token \
		--from-file=GITLAB_TOKEN=/dev/fd/3 \
		3< <(printf '%s' "$TOKEN")
	;;
schedules)
	# Plays the allowlisted pipeline schedules for dashboard-proxy (#317).
	# Maintainer, because playing a schedule on protected main needs it; who may
	# play is decided by dashboard-proxy (DASHBOARD_MANAGE / ops:run), so the role
	# only bounds a leak. Rotated by re-running with FORCE=1.
	OUT=sealed-gitlab-schedules-token.yaml
	if [[ -f $MANIFESTS/$OUT && ${FORCE:-} != 1 ]]; then
		die "manifests/$OUT exists; re-run with FORCE=1 to replace it (and revoke the old project token)"
	fi
	from_env PAT GITLAB_ENV || die 'schedules needs GITLAB_ENV with api scope'
	command -v curl >/dev/null || die 'curl not on PATH'
	EXPIRES=$(python3 -c 'import datetime; print(datetime.date.today() + datetime.timedelta(days=364))')
	PAIR=$(curl -sS --fail --max-time 30 -X POST \
		--config /dev/fd/3 \
		--data-urlencode "name=schedules-$(date +%Y%m%d)" \
		--data-urlencode "scopes[]=api" \
		--data-urlencode "access_level=40" \
		--data-urlencode "expires_at=$EXPIRES" \
		"$GITLAB_API/projects/${PROJECT_PATH//\//%2F}/access_tokens" \
		3< <(printf 'header = "PRIVATE-TOKEN: %s"\n' "$PAT") \
		| python3 -c 'import sys,json; d=json.load(sys.stdin); print(d["id"], d["token"])') \
		|| die 'project token creation failed -- GITLAB_ENV needs api scope and Maintainer on the project'
	TOKEN=${PAIR#* }
	printf 'created project token id %s (schedules, Maintainer, expires %s)\n' "${PAIR%% *}" "$EXPIRES" >&2
	curl -sS --fail --max-time 30 -o /dev/null \
		--config /dev/fd/3 \
		"$GITLAB_API/projects/${PROJECT_PATH//\//%2F}/pipeline_schedules?per_page=1" \
		3< <(printf 'header = "PRIVATE-TOKEN: %s"\n' "$TOKEN") \
		|| die "project token ${PAIR%% *} cannot list schedules -- not sealing it; revoke it in GitLab"
	printf 'verified: the token lists schedules\n' >&2
	seal 'schedules token' "$OUT" \
		generic gitlab-schedules-token \
		--from-file=GITLAB_SCHEDULES_TOKEN=/dev/fd/3 \
		3< <(printf '%s' "$TOKEN")
	;;
*)
	die 'usage: seal.sh {runner-token|deploy-runner-token|windows-runner-token|registry|push-token|repo-read|api-read|agent-worker|agent-reviewer|discordsh|schedules}'
	;;
esac
