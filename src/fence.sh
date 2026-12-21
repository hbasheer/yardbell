#!/bin/sh
# A fence, not a wall: the agent works with the person's own login, so a command written to get
# around it could pass.

me=${0##*/}

# Every folder with a fence in it is passed over, so a session started inside another one never
# loops between two fences. The program run last is passed over once, so a wrapper of the same
# name that calls the command again reaches the real one.
find_real() {
	real= first=
	set -f
	old=$IFS
	IFS=:
	for d in $PATH; do
		[ -n "$d" ] || d=.
		[ -f "$d/.yardbell-fence" ] && continue
		c=$d/$me
		[ -f "$c" ] && [ -x "$c" ] || continue
		[ -n "$first" ] || first=$c
		[ "$c" = "${YARDBELL_FENCE_PASSED:-}" ] && continue
		real=$c
		break
	done
	IFS=$old
	set +f
	real=${real:-$first}
}

run_real() {
	if [ -z "$real" ]; then
		echo "$me: command not found" >&2
		exit 127
	fi
	YARDBELL_FENCE_PASSED=$real
	export YARDBELL_FENCE_PASSED
	exec "$real" "$@"
}

one_line() {
	printf '%s' "$1" | tr -d '\n\r' | cut -c 1-150
}

write_down() {
	[ -n "${TMUX_PANE:-}" ] || return 0
	n=$(tmux display -p -t "$TMUX_PANE" '#{session_name}' 2>/dev/null)
	case $n in '' | */* | .*) return 0 ;; esac
	d=${HOME:-}/.cache/yardbell/merges
	(
		umask 077
		mkdir -p "$d" &&
			printf '%s\n%s\n%s\n%s\n' "$(date +%s)" "$(one_line "$1")" "$(one_line "$2")" "$(one_line "$(pwd -P)")" >"$d/.$n.$$" &&
			mv -f "$d/.$n.$$" "$d/$n"
	) 2>/dev/null || rm -f "$d/.$n.$$" 2>/dev/null
	return 0
}

refuse_merge() {
	write_down "$1" "$2"
	echo 'Yardbell: agents do not merge. The person was asked to merge it, so stop here and say that it is ready.' >&2
	exit "${refused_with:-1}"
}

# A merge endpoint read with GET only says whether it was merged.
writes() {
	case $method in '' | GET | get | Get) return 1 ;; esac
	return 0
}

check_api() {
	method= hit= what= repo=
	prev=
	for a in "$@"; do
		case $prev in -X | --method) method=$a ;; esac
		case $a in
		-X?*) method=${a#-X} ;;
		--method=*) method=${a#--method=} ;;
		esac
		prev=$a
	done
	for a in "$@"; do
		case $a in
		*mergePullRequest* | *enablePullRequestAutoMerge* | *enqueuePullRequest* | *mergeRequestAccept*)
			hit=1
			;;
		*/merges | */merges\?*)
			[ "$me" = gh ] && hit=1
			;;
		*pulls/*/merge | *pulls/*/merge\?* | *merge_requests/*/merge | *merge_requests/*/merge\?*)
			if writes; then
				hit=1
				what=$(printf '%s' "$a" | sed -n -E 's#.*(pulls|merge_requests)/([0-9]+)/merge.*#\2#p')
			fi
			;;
		esac
		case $a in
		repos/*/*/* | /repos/*/*/*)
			repo=$(printf '%s' "$a" | sed -n 's#^/*repos/\([^/]*/[^/]*\)/.*#\1#p')
			;;
		esac
	done
	[ -z "$hit" ] || refuse_merge "$what" "$repo"
}

check_forge() {
	w1= w2= w3= repo= pass=
	while [ $# -gt 0 ]; do
		case $1 in
		-R | --repo) repo=${2:-} && shift ;;
		--repo=*) repo=${1#--repo=} ;;
		-R?*) repo=${1#-R} ;;
		-h | --help | --disable-auto) pass=1 ;;
		-t | --subject | -b | --body | -F | --body-file | -A | --author-email | --match-head-commit | -m | --message | --squash-message | --sha)
			shift
			;;
		-*) ;;
		*)
			if [ -z "$w1" ]; then
				w1=$1
			elif [ -z "$w2" ]; then
				w2=$1
			elif [ -z "$w3" ]; then
				w3=$1
			fi
			;;
		esac
		[ $# -gt 0 ] && shift
	done
	[ -z "$pass" ] || return 0
	case $me:$w1:$w2 in
	gh:pr:merge | glab:mr:merge | glab:mr:accept) refuse_merge "$w3" "$repo" ;;
	esac
}

q() {
	printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"
}

# The dry run with the same arguments lists exactly which branches the push would change.
check_push() {
	globals= sub= skip= at=0
	for a in "$@"; do
		at=$((at + 1))
		if [ -n "$skip" ]; then
			skip=
			globals="$globals $(q "$a")"
			continue
		fi
		case $a in
		-C | -c | --git-dir | --work-tree | --namespace | --super-prefix | --config-env)
			skip=1
			globals="$globals $(q "$a")"
			;;
		-*) globals="$globals $(q "$a")" ;;
		*)
			sub=$a
			break
			;;
		esac
	done
	[ -n "$sub" ] || return 0
	if [ "$sub" != push ]; then
		case $sub in *[!A-Za-z0-9-]*) return 0 ;; esac
		alias=$(eval "\"\$real\" $globals config --get \"alias.\$sub\"" 2>/dev/null) || return 0
		case $alias in push | "push "*) ;; *) return 0 ;; esac
	fi
	shift "$at"
	opts= refs= ended=
	for a in "$@"; do
		if [ -z "$ended" ]; then
			case $a in
			--dry-run | -n) return 0 ;;
			--) ended=1 ;;
			esac
		fi
		if [ -n "$ended" ]; then refs="$refs $(q "$a")"; else opts="$opts $(q "$a")"; fi
	done
	# Last, so that -q, --no-dry-run or --no-porcelain in the push cannot turn them off.
	out=$(eval "\"\$real\" $globals \"\$sub\" $opts --dry-run --porcelain --no-verify --no-quiet $refs")
	status=$?
	if [ $status -ne 0 ]; then
		[ -z "$out" ] || printf '%s\n' "$out"
		exit $status
	fi
	heads=" main master $(eval "\"\$real\" $globals for-each-ref --format='%(symref:lstrip=3)' 'refs/remotes/*/HEAD'" 2>/dev/null | tr '\n' ' ') "
	tab=$(printf '\t')
	while IFS=$tab read -r flag refs _; do
		case $flag in ' ' | + | - | '*') ;; *) continue ;; esac
		to=${refs##*:}
		case $to in refs/heads/*) ;; *) continue ;; esac
		b=${to#refs/heads/}
		case $heads in
		*" $b "*)
			echo "Yardbell: agents do not push to $b here. Push a branch and open a pull request." >&2
			exit 1
			;;
		esac
	done <<EOF
$out
EOF
}

# Claude Code's hook for the merge tools of MCP servers runs this copy with the call on stdin, and
# exit code 2 is what blocks a tool there.
if [ "$me" = merge-tool ]; then
	call=$(tr -d '\n')
	field() {
		printf '%s' "$call" | sed -n -E "s/.*\"($1)\" *: *\"?([^\",}]*).*/\\2/p"
	}
	what=$(field 'pull_number|pullNumber|merge_request_iid|mergeRequestIid|iid')
	owner=$(field owner)
	name=$(field repo)
	repo=$(field 'project_id|projectId')
	[ -z "$owner" ] || [ -z "$name" ] || repo=$owner/$name
	refused_with=2
	refuse_merge "$what" "$repo"
fi

find_real
case $me in
gh | glab)
	check_forge "$@"
	[ "$w1" != api ] || check_api "$@"
	;;
git)
	[ "${YARDBELL_PROTECT_MAIN:-}" != 1 ] || [ -z "$real" ] || check_push "$@"
	;;
esac
run_real "$@"
