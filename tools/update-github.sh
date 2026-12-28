#!/bin/bash
# Uploads the changes in this folder to GitHub, where Actions builds and publishes a new version.
# Started by "Push everything.bat" with the Bash of Git for Windows. Safe to run again.
# "Push website.bat" starts it with the word "website". It then uploads only that folder, leaves all
# other changes where they are, and makes no new version.
# It needs only Git and the GitHub sign-in that Git keeps. Everything it reads from GitHub is public.
set -uo pipefail
export LC_ALL=C.UTF-8

branch=main
workflow=release.yml
api=${PARAPAR_API:-https://api.github.com}
# A change in one of these needs a new version. The website and the documents do not.
app_paths=(src android ':!android/signed' assets build.rs Cargo.toml Cargo.lock rust-toolchain.toml)
version_files='Cargo.toml|Cargo.lock|CHANGELOG.md'
secret_path='(\.(p12|pfx|jks|keystore|pem|key)|(^|/)(password\.txt|\.env(\.(local|production))?))$|(^|/)android-signing(/|$)'
secret_text='BEGIN [A-Z ]*PRIVATE KEY|gh[pousr]_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{60}|MC4CAQAwBQYDK2Vw[A-Za-z0-9+/]{20}'
max_file_bytes=$((95 * 1024 * 1024)) # GitHub refuses files over 100 MB.

mode=${1:-everything}
case $mode in
    everything) scope=(.) ;;
    website) scope=(website) ;;
    *) echo "Unknown word: $mode. Use 'website' or nothing." >&2; exit 1 ;;
esac
outside=(. ':!website')

temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
root=$PWD

step() { printf '\n\033[36m> %s\033[0m\n' "$1"; }
stop() { printf '\n\033[31mSTOPPED: %s\033[0m\n' "$1"; exit 1; }
# Reads an answer without the line end that some Windows consoles add.
ask() { local answer=; read -r -p "$1" answer || true; printf '%s' "${answer%$'\r'}"; }

git_() {
    git -c safe.directory="$root" -c safe.directory="$(cygpath -m "$root" 2> /dev/null || echo "$root")" \
        -c core.quotepath=false -c core.safecrlf=false "$@"
}
# Runs git, shows its message and stops when it fails.
must_git() { git_ "$@" 2> "$temp/git-error" || stop "git $1 failed: $(< "$temp/git-error")"; }

# Puts the public answer of GitHub into 'answer'. Returns 1 when the thing does not exist, 2 at any other failure.
github() { # path
    local code
    answer=
    code=$(curl -sS -L -m 30 -o "$temp/answer" -w '%{http_code}' "$api/$1" 2> /dev/null) || return 2
    case $code in
        200) answer=$(tr -d '\r' < "$temp/answer") ;;
        404) return 1 ;;
        *) return 2 ;;
    esac
}
# Prints the first value with this name in 'answer'.
field() { grep -oE "\"$1\": *(\"[^\"]*\"|[0-9a-z]+)" <<< "$answer" | head -n 1 | sed -E 's/^"[^"]*": *//; s/"//g'; }

check_paths() { # list of files on the input
    local bad
    bad=$(grep -m1 -E "$secret_path") || return 0
    stop "This file must stay secret, so nothing was uploaded: $bad
Move it out of this folder, then run this again."
}

# Saves the changes in this folder. Sets 'summary' to what the person says about them.
save_changes() {
    local changes count leak path size
    summary=
    changes=$(must_git status --porcelain --untracked-files=all -- "${scope[@]}") || exit 1
    [ -n "$changes" ] || return 0
    count=$(wc -l <<< "$changes")
    step "Changes to upload: $((count))"
    head -n 15 <<< "$changes" | sed 's/^/  /'
    [ "$count" -le 15 ] || echo "  and $((count - 15)) more"

    must_git ls-files --modified --others --exclude-standard -- "${scope[@]}" > "$temp/paths"
    check_paths < "$temp/paths"
    while IFS= read -r path; do
        [ -f "$path" ] || continue
        size=$(wc -c < "$path")
        [ "$size" -le "$max_file_bytes" ] || stop "This file is too large for GitHub: $path"
    done < "$temp/paths"
    # This runs before the commit, because a later commit does not remove a key from the history.
    leak=$(git_ grep --untracked -l -I -E "$secret_text" -- "${scope[@]}")
    case $? in
        0) stop "This file contains a password or key, so nothing was uploaded: $leak
Remove it from the file, then run this again." ;;
        1) ;;
        *) stop 'Could not check the files for passwords.' ;;
    esac

    echo
    summary=$(ask 'What changed? One sentence, or just Enter: ')
    summary=${summary:-Small improvements}
    must_git add --all -- "${scope[@]}"
    # With a path, Git leaves out everything else, also what is already marked for the next commit.
    if [ "$mode" = website ]; then commit "$summary" -- website; else commit "$summary"; fi
}

commit() { # message, more words for git
    printf '%s\n' "$1" > "$temp/message"
    must_git "${identity[@]}" commit --quiet --cleanup=whitespace --file "$temp/message" "${@:2}"
}

# Tells which changes stay on this PC when only the website is uploaded.
name_the_rest() {
    local rest
    rest=$(must_git status --porcelain --untracked-files=all -- "${outside[@]}") || exit 1
    [ -n "$rest" ] || return 0
    step "Not uploaded, because it is outside the website folder: $(($(wc -l <<< "$rest")))"
    head -n 15 <<< "$rest" | sed 's/^/  /'
    echo '  These changes stay on this PC as they are. "Push everything.bat" uploads them.'
}

app_version() { sed -n 's/^version = "\([0-9]*\.[0-9]*\.[0-9]*\)".*/\1/p' Cargo.toml | head -n 1; }
has_tag() { git_ rev-parse --quiet --verify "refs/tags/v$1" > /dev/null; }

# Two sides that both made a new version always conflict in the version number and at the top of
# the change log. This keeps the higher number and the notes of both. Fails when there is more.
resolve_versions() { # conflicted files
    local file side
    grep -qvxE "$version_files" <<< "$1" && return 1
    while IFS= read -r file; do
        if [ "$file" = CHANGELOG.md ]; then
            for side in 1 2 3; do git_ show ":$side:$file" | tr -d '\r' > "$temp/side$side" || return 1; done
            # Prints every version once, newest first. The text on GitHub (side 3) wins where it was
            # changed there, because it may be published already.
            awk '
                FNR == 1 { side++; key = "" }
                /^## \[/ { key = $2; gsub(/[][]/, "", key); if (!(key in seen)) { seen[key] = 1; keys[++count] = key } }
                { if (key == "") { if (side == 2) intro = intro $0 "\n" } else text[side, key] = text[side, key] $0 "\n" }
                function trim(value) { sub(/\n+$/, "", value); return value }
                function rank(key, part) { return split(key, part, ".") == 3 ? part[1] * 1000000 + part[2] * 1000 + part[3] : 1e12 }
                END {
                    for (i = 2; i <= count; i++) {
                        key = keys[i]
                        for (j = i - 1; j > 0 && rank(keys[j]) < rank(key); j--) keys[j + 1] = keys[j]
                        keys[j + 1] = key
                    }
                    printf "%s", intro
                    for (i = 1; i <= count; i++) {
                        ours = trim(text[2, keys[i]]); theirs = trim(text[3, keys[i]])
                        use = theirs != "" && (ours == "" || theirs != trim(text[1, keys[i]])) ? theirs : ours
                        if (use != "") { printf "%s%s\n", (shown++ ? "\n" : ""), use }
                    }
                }' "$temp/side1" "$temp/side2" "$temp/side3" > "$temp/merged" || return 1
        else
            # Replaces a conflict that holds only two version lines.
            tr -d '\r' < "$file" | awk '
                function rank(text, part) { split(text, part, /[".]/); return part[2] * 1000000 + part[3] * 1000 + part[4] }
                /^<<<<<<< / { inside = 1; lines = 0; next }
                inside && /^=======$/ { next }
                inside && /^>>>>>>> / { if (lines != 2) exit 1; print (rank(line[1]) > rank(line[2]) ? line[1] : line[2]); inside = 0; next }
                inside { if ($0 !~ /^version = "[0-9.]+"$/) exit 1; line[++lines] = $0; next }
                { print }' > "$temp/merged" || return 1
        fi
        cp "$temp/merged" "$file" && git_ add -- "$file" || return 1
    done <<< "$1"
}

merge_github() {
    local files error
    must_git fetch --quiet --tags origin "$branch"
    error=$(git_ "${identity[@]}" merge --no-edit --quiet "origin/$branch" 2>&1) && return
    files=$(git_ diff --name-only --diff-filter=U)
    if [ -n "$files" ] && resolve_versions "$files"; then
        must_git "${identity[@]}" commit --quiet --no-edit
        return
    fi
    git_ merge --abort 2> /dev/null
    stop "GitHub has changes in the same lines as this folder, so nothing was uploaded. Your changes are still here. Ask Claude to combine these files:
${files:-$error}"
}

# Raises the version when the app changed after the current version was published.
raise_version() {
    local old new items
    old=$(app_version)
    [ -n "$old" ] || stop 'Cargo.toml has no version like "1.2.3".'
    has_tag "$old" || return 0
    git_ diff --quiet "v$old" HEAD -- "${app_paths[@]}" && return
    new=$old
    while has_tag "$new"; do new=${new%.*}.$((${new##*.} + 1)); done

    items=${summary:-$(git_ log --no-merges --format=%s "v$old..HEAD" -- "${app_paths[@]}")}
    { printf '## [%s] - %s\n\n### Changed\n\n' "$new" "$(date +%Y-%m-%d)"; sed 's/^/- /' <<< "$items"; echo; } > "$temp/entry"

    awk -v new="$new" '!done && /^version = "/ { $0 = "version = \"" new "\""; done = 1 } { print } END { exit !done }' Cargo.toml > "$temp/toml" &&
        awk -v new="$new" 'own && /^version = "/ { $0 = "version = \"" new "\""; done = 1 } { own = $0 ~ /^name = "parapar"\r?$/; print } END { exit !done }' Cargo.lock > "$temp/lock" &&
        awk -v entry="$temp/entry" '!done && /^## \[/ { while ((getline line < entry) > 0) print line; done = 1 } { print } END { exit !done }' CHANGELOG.md > "$temp/log" ||
        stop "Could not write version $new."
    cp "$temp/toml" Cargo.toml && cp "$temp/lock" Cargo.lock && cp "$temp/log" CHANGELOG.md || stop "Could not write version $new."
    must_git add Cargo.toml Cargo.lock CHANGELOG.md
    commit "Release $new"
    echo "New version: $new (was $old)"
}

wait_for_build() { # commit
    local id='' status='' result='' failures=0 page="https://github.com/$repository/actions"
    echo 'Building on GitHub. This takes several minutes. You may close this window, the build goes on.'
    while [ "$status" != completed ]; do
        printf .
        # Without a sign-in, GitHub answers only 60 questions in an hour.
        sleep "${PARAPAR_WAIT:-20}"
        if github "repos/$repository/actions/workflows/$workflow/runs?head_sha=$1&per_page=1" && [ -n "$(field status)" ]; then
            id=$(field id) status=$(field status) result=$(field conclusion) failures=0
        else
            failures=$((failures + 1))
            [ $failures -lt 6 ] || stop "The upload is done, but the state of the build could not be read. Look at $page"
        fi
    done
    echo
    [ "$result" = success ] || stop "The upload is done, but the build ended with '$result', so no new version was published.
Open this page to see why, or send the link to Claude:
$page/runs/$id"
}

main() {
    [ -e .git ] || stop "This folder has no '.git' folder. Use one made with 'git clone'."
    local current remote owner page head account_id='' version builds=
    current=$(must_git rev-parse --abbrev-ref HEAD) || exit 1
    [ "$current" = "$branch" ] || stop "This folder is on the branch '$current'. Switch to '$branch', then run this again."
    remote=$(git_ config --get remote.origin.url)
    [[ $remote =~ github\.com[:/]([^/]+/[^/]+)$ ]] || stop "'origin' is not a GitHub repository."
    repository=${BASH_REMATCH[1]%.git}
    owner=${repository%%/*}
    page=https://github.com/$repository

    # This address of GitHub keeps the real email address out of the public history.
    github "users/$owner" && account_id=$(field id)
    identity=(-c "user.name=$owner" -c "user.email=${account_id:+$account_id+}$owner@users.noreply.github.com")

    save_changes
    [ "$mode" = everything ] || name_the_rest
    step "Getting the newest state of $repository"
    merge_github
    if [ "$mode" = everything ]; then
        raise_version
    elif ! git_ diff --quiet "origin/$branch" HEAD -- "${outside[@]}"; then
        stop 'Changes of the app are already saved in this folder but not on GitHub yet, and Git can only upload them together
with the website. Nothing was uploaded, and nothing is lost. Open "Push everything.bat" to upload both.'
    fi
    # GitHub starts no build when only the website changed.
    git_ diff --quiet "origin/$branch" HEAD -- "${outside[@]}" || builds=yes

    # Every file that was ever saved is uploaded, not only the current ones.
    must_git log HEAD --name-only --pretty=format: > "$temp/paths"
    check_paths < "$temp/paths"
    must_git log "origin/$branch..HEAD" -G "$secret_text" --extended-regexp --oneline > "$temp/leaks"
    [ ! -s "$temp/leaks" ] || stop "A saved change contains a password or key, so nothing was uploaded. Ask Claude to remove it from the history:
$(< "$temp/leaks")"

    version=$(app_version)
    head=$(must_git rev-parse HEAD) || exit 1
    if [ "$head" = "$(git_ rev-parse "origin/$branch")" ]; then
        printf '\nNothing new to upload.\n'
        [ "$mode" = everything ] || return 0
        # The code is there, but its build failed or is still running.
        has_tag "$version" || stop "Version $version is not published yet. Open $page/actions, choose the last Release run and click 'Re-run jobs'."
    else
        step "Uploading to $repository"
        must_git push --quiet origin "HEAD:$branch"
        if [ -z "$builds" ]; then
            printf '\n\033[32mDone. The website changes are on GitHub.\033[0m\n'
            echo 'Vercel now publishes them by itself. That takes a few minutes. The state is on https://vercel.com/dashboard'
            return 0
        fi
        wait_for_build "$head"
    fi

    printf '\n\033[32mDone. Everything is on GitHub. The newest version is %s.\033[0m\n  %s\n' "$version" "$page/releases/tag/v$version"
    printf '\nLink that always gives the newest version:\n  %s\n' "$page/releases/latest/download/Parapar-Windows.zip"
}

# In a function and with this exit, Bash has read the whole file before the update replaces it.
main "$@"
exit
