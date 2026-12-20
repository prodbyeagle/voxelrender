#!/bin/sh
# Every crate has its own version YY.M.N. YY is the year without the century, M is
# the month without a leading zero, and N counts the versions of that crate in
# that month, starting at 1. A commit that changes a crate raises N by one, or
# starts again at YY.M.1 when the month has changed.
set -eu
cd "$(dirname "$0")/.."

failed=0

# Prints "YY M N" when $1 is a version in that form.
parse_version() {
    echo "$1" | awk -F. '
        NF == 3 && $1 ~ /^[0-9][0-9]$/ && $2 ~ /^[1-9][0-9]?$/ && $3 ~ /^[1-9][0-9]*$/ && $2 + 0 <= 12 {
            print $1, $2, $3
            exit 0
        }
        { exit 1 }
    '
}

version_of() {
    sed -n 's/^version = "\(.*\)"/\1/p' "$1"
}

# True when $1 is a higher YY.M.N than $2, or when $2 is still the old 0.x scheme.
is_newer() {
    new=$1
    old=$2
    if ! parse_version "$old" >/dev/null; then
        parse_version "$new" >/dev/null
        return
    fi
    set -- $(parse_version "$new")
    new_y=$1 new_m=$2 new_n=$3
    set -- $(parse_version "$old")
    old_y=$1 old_m=$2 old_n=$3
    [ "$new_y" -gt "$old_y" ] && return 0
    [ "$new_y" -eq "$old_y" ] && [ "$new_m" -gt "$old_m" ] && return 0
    [ "$new_y" -eq "$old_y" ] && [ "$new_m" -eq "$old_m" ] && [ "$new_n" -gt "$old_n" ]
}

# $1 crate dir, $2 new version, $3 old version or empty, $4 year, $5 month
expect_bump() {
    crate=$1
    version=$2
    old=$3
    year=$4
    month=$5

    parsed=$(parse_version "$version") || {
        echo "error: $crate version $version is not YY.M.N" >&2
        failed=1
        return
    }
    set -- $parsed
    got_y=$1 got_m=$2 got_n=$3

    if [ "$got_y" -ne "$year" ] || [ "$got_m" -ne "$month" ]; then
        echo "error: $crate changed, so its version must use $year.$month, not $version" >&2
        failed=1
        return
    fi

    if [ -z "$old" ]; then
        if [ "$got_n" -ne 1 ]; then
            echo "error: $crate is new, so its version must be $year.$month.1" >&2
            failed=1
        fi
        return
    fi

    if [ "$version" = "$old" ]; then
        echo "error: $crate changed, but its version is still $version" >&2
        failed=1
        return
    fi

    if ! is_newer "$version" "$old"; then
        echo "error: $crate version $version is not newer than $old" >&2
        failed=1
        return
    fi

    if parse_version "$old" >/dev/null; then
        set -- $(parse_version "$old")
        old_y=$1 old_m=$2 old_n=$3
        if [ "$old_y" -eq "$year" ] && [ "$old_m" -eq "$month" ]; then
            want=$((old_n + 1))
            if [ "$got_n" -ne "$want" ]; then
                echo "error: $crate version must be $year.$month.$want, not $version" >&2
                failed=1
            fi
        elif [ "$got_n" -ne 1 ]; then
            echo "error: $crate starts a new month, so its version must be $year.$month.1" >&2
            failed=1
        fi
    elif [ "$got_n" -ne 1 ]; then
        echo "error: $crate moves to YY.M.N, so its version must be $year.$month.1" >&2
        failed=1
    fi
}

today_year=$(date +%y)
today_month=$(date +%-m)

# Uncommitted work, then the last commit, then every commit on this branch since main.
merging=0
if git rev-parse -q --verify MERGE_HEAD >/dev/null; then
    merging=1
fi
for crate in crates/*/; do
    manifest="${crate}Cargo.toml"
    version=$(version_of "$manifest")
    if ! parse_version "$version" >/dev/null; then
        # The tree still holds 0.x until the first commit of this scheme.
        if [ -z "$(git status --porcelain -- "$crate")" ]; then
            echo "error: $crate version $version is not YY.M.N" >&2
            failed=1
        fi
    fi

    if [ "$merging" -eq 0 ] && [ -n "$(git status --porcelain -- "$crate")" ]; then
        old=$(git show "HEAD:$manifest" 2>/dev/null | sed -n 's/^version = "\(.*\)"/\1/p' || true)
        expect_bump "$crate" "$version" "$old" "$today_year" "$today_month"
    fi
done

check_commit() {
    commit=$1
    parent=$(git rev-parse "$commit^")
    year=$(git show -s --format=%cd --date=format:%y "$commit")
    month=$(git show -s --format=%cd --date=format:%m "$commit")
    month=$(echo "$month" | sed 's/^0//')

    for crate in crates/*/; do
        manifest="${crate}Cargo.toml"
        git cat-file -e "$commit:$manifest" 2>/dev/null || continue
        version=$(git show "$commit:$manifest" | sed -n 's/^version = "\(.*\)"/\1/p')
        if git diff --quiet "$parent" "$commit" -- "$crate"; then
            if ! parse_version "$version" >/dev/null; then
                # Commits from before this scheme keep their old numbers.
                :
            fi
            continue
        fi
        old=$(git show "$parent:$manifest" 2>/dev/null | sed -n 's/^version = "\(.*\)"/\1/p' || true)
        if [ -n "$old" ] && ! parse_version "$old" >/dev/null && ! parse_version "$version" >/dev/null; then
            # Keep commits from before the YY.M.N convention; validate the migration commit and
            # every versioned commit after it normally.
            continue
        fi
        expect_bump "$crate" "$version" "$old" "$year" "$month"
    done
}

if [ -z "$(git status --porcelain -- crates)" ]; then
    if git rev-parse --verify origin/main >/dev/null 2>&1; then
        base=$(git merge-base HEAD origin/main)
        if [ "$base" != "$(git rev-parse HEAD)" ]; then
            for commit in $(git rev-list --reverse --no-merges "$base"..HEAD); do
                check_commit "$commit"
            done
        elif git rev-parse --verify HEAD~1 >/dev/null 2>&1; then
            check_commit HEAD
        fi
    elif git rev-parse --verify HEAD~1 >/dev/null 2>&1; then
        check_commit HEAD
    fi
fi

exit $failed
