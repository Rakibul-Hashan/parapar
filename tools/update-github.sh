#!/bin/bash
# Uploads the changes in this folder to GitHub, where Actions builds and publishes a new version.
# Started by "Update GitHub.bat" with the Bash of Git for Windows. Safe to run again.
set -uo pipefail
export LC_ALL=C.UTF-8 GIT_TERMINAL_PROMPT=0 GH_PROMPT_DISABLED=1

branch=main
workflow=release.yml
site_workflow=website.yml
# A change in one of these needs a new version. The website and the documents do not.
app_paths=(src android assets build.rs Cargo.toml Cargo.lock)
version_files='Cargo.toml|Cargo.lock|CHANGELOG.md'
secret_path='(\.(p12|pfx|jks|keystore|pem|key)|(^|/)(password\.txt|\.env(\.(local|production))?))$|(^|/)android-signing(/|$)'
secret_text='BEGIN [A-Z ]*PRIVATE KEY|gh[pousr]_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{60}'
max_file_bytes=$((95 * 1024 * 1024)) # GitHub refuses files over 100 MB.

temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
root=$PWD

step() { printf '\n\033[36m> %s\033[0m\n' "$1"; }
warn() { printf '\033[33mWARNING: %s\033[0m\n' "$1"; }
stop() { printf '\n\033[31mSTOPPED: %s\033[0m\n' "$1"; exit 1; }
is_yes() { case ${1,,} in y | yes) return 0 ;; *) return 1 ;; esac; }
# Reads an answer without the line end that some Windows consoles add.
ask() { local answer=; read -r -p "$1" answer || true; printf '%s' "${answer%$'\r'}"; }

git_() {
    git -c safe.directory="$root" -c safe.directory="$(cygpath -m "$root" 2> /dev/null || echo "$root")" \
        -c core.quotepath=false -c core.safecrlf=false \
        -c credential.helper= -c 'credential.helper=!gh auth git-credential' "$@"
}
# Runs git, shows its message and stops when it fails.
must_git() { git_ "$@" 2> "$temp/git-error" || stop "git $1 failed: $(< "$temp/git-error")"; }

# Prints a value from GitHub. Returns 1 when GitHub says that the thing does not exist.
github() { # path, jq filter
    # With an error, gh prints the answer of GitHub as if it were the value.
    if gh api "$1" --jq "$2" > "$temp/gh-answer" 2> "$temp/gh-error"; then
        tr -d '\r' < "$temp/gh-answer"
        return 0
    fi
    grep -q 'HTTP 404' "$temp/gh-error" && return 1
    # This may run in a subshell, so the caller also stops when it sees code 2.
    printf '\n\033[31mGitHub did not answer: %s\033[0m\n' "$(< "$temp/gh-error")" >&2
    return 2
}
# Puts the value into the variable, empty when it does not exist, and stops at any other failure.
load() { # variable, path, jq filter
    local value code=0
    value=$(github "$2" "$3") || code=$?
    [ $code = 2 ] && stop 'GitHub could not be reached. Try again later.'
    printf -v "$1" '%s' "$value"
}

install_gh() {
    command -v gh > /dev/null && return
    # A window that was open during the installation does not know the new program yet.
    PATH=$PATH:"/c/Program Files/GitHub CLI"
    command -v gh > /dev/null && return
    command -v winget > /dev/null || stop 'GitHub CLI is missing. Install it from https://cli.github.com, then run this again.'
    step 'Installing GitHub CLI (Windows may ask for permission)'
    winget install --id GitHub.cli --exact --source winget --accept-package-agreements --accept-source-agreements
    command -v gh > /dev/null || stop 'GitHub CLI is still missing. Install it from https://cli.github.com, then run this again.'
}

sign_in() {
    local answer scopes attempt can_push=''
    for attempt in 1 2 3; do
        if answer=$(gh api --include user 2> "$temp/gh-error" | tr -d '\r'); then
            scopes=$(sed -n 's/^x-oauth-scopes: *//Ip' <<< "$answer")
            # GitHub accepts a change of the build instructions only with the 'workflow' permission.
            # A token without this header has its permissions set in another way.
            if [ -z "$scopes" ] || grep -qw workflow <<< "$scopes"; then
                login=$(gh api user --jq .login | tr -d '\r')
                account_id=$(gh api user --jq .id | tr -d '\r')
                load can_push "repos/$repository" .permissions.push
                [ "$can_push" = true ] && return
                warn "The GitHub account '$login' may not change $repository."
            fi
        fi
        grep -qiE 'error connecting|dial tcp|no such host|timeout' "$temp/gh-error" && stop 'GitHub could not be reached. Check the internet connection, then run this again.'
        [ $attempt = 3 ] && break
        step "Sign in to GitHub as ${repository%%/*} in the browser"
        GH_PROMPT_DISABLED='' gh auth login --hostname github.com --git-protocol https --web --scopes workflow
    done
    stop "Sign in to github.com as ${repository%%/*} in your browser, then run this again."
}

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
    changes=$(must_git status --porcelain --untracked-files=all) || exit 1
    [ -n "$changes" ] || return 0
    count=$(wc -l <<< "$changes")
    step "Changes in this folder: $((count))"
    head -n 15 <<< "$changes" | sed 's/^/  /'
    [ "$count" -le 15 ] || echo "  and $((count - 15)) more"

    must_git ls-files --modified --others --exclude-standard > "$temp/paths"
    check_paths < "$temp/paths"
    while IFS= read -r path; do
        [ -f "$path" ] || continue
        size=$(wc -c < "$path")
        [ "$size" -le "$max_file_bytes" ] || stop "This file is too large for GitHub: $path"
    done < "$temp/paths"
    # This runs before the commit, because a later commit does not remove a key from the history.
    leak=$(git_ grep --untracked -l -I -E "$secret_text")
    case $? in
        0) stop "This file contains a password or key, so nothing was uploaded: $leak
Remove it from the file, then run this again." ;;
        1) ;;
        *) stop 'Could not check the files for passwords.' ;;
    esac

    echo
    summary=$(ask 'What changed? One sentence, or just Enter: ')
    summary=${summary:-Small improvements}
    must_git add --all
    commit "$summary"
}

commit() { printf '%s\n' "$1" > "$temp/message"; must_git "${identity[@]}" commit --quiet --cleanup=whitespace --file "$temp/message"; }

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

# Stores the Android signing key as encrypted secrets of the repository. Actions can use
# them, but nobody can read them back.
store_signing_key() {
    local names folder key=
    load names "repos/$repository/actions/secrets?per_page=100" '.secrets[].name'
    grep -qx ANDROID_KEYSTORE_BASE64 <<< "$names" && grep -qx ANDROID_KEYSTORE_PASSWORD <<< "$names" && return
    for folder in "$HOME/Downloads" "$root/../android-signing"; do
        if [ -f "$folder/parapar.p12" ] && [ -f "$folder/password.txt" ]; then key=$folder; break; fi
    done
    if [ -z "$key" ]; then
        warn 'The build has no Android signing key, so it cannot make a new Android app.
Put parapar.p12 and password.txt into your Downloads folder and run this again.'
        is_yes "$(ask 'Go on without a new Android app? Type yes: ')" || stop 'Nothing was uploaded.'
        return
    fi
    step 'Storing the Android signing key encrypted on GitHub'
    base64 "$key/parapar.p12" | tr -d '\r\n' | gh secret set ANDROID_KEYSTORE_BASE64 --repo "$repository" > /dev/null &&
        tr -d '\r\n' < "$key/password.txt" | gh secret set ANDROID_KEYSTORE_PASSWORD --repo "$repository" > /dev/null ||
        stop 'GitHub did not store the signing key.'
    echo 'Keep your own copy in a safe place, outside this folder.'
}

# Turns on GitHub Pages. A failure here must not stop the upload of the app.
enable_website() {
    gh api -X POST "repos/$repository/pages" -f build_type=workflow > /dev/null 2> "$temp/gh-error" && return
    grep -q 'HTTP 409' "$temp/gh-error" && return
    warn "GitHub did not turn on the website: $(< "$temp/gh-error")
Turn it on at https://github.com/$repository/settings/pages with 'GitHub Actions' as the source."
    return 1
}

start_workflow() { gh api -X POST "repos/$repository/actions/workflows/$1/dispatches" -f ref="$branch" > /dev/null || stop "GitHub could not start $1."; }
# Prints id, status, result and address of the newest run for a commit.
last_run() { github "repos/$repository/actions/workflows/$1/runs?head_sha=$2&per_page=1" '.workflow_runs[0] // empty | "\(.id) \(.status) \(.conclusion) \(.html_url)"'; }

wait_for_build() { # commit, id of an earlier run
    local id='' status result url attempt next
    for attempt in {1..20}; do
        read -r id status result url <<< "$(last_run "$workflow" "$1" 2> /dev/null)"
        [ -n "$id" ] && [ "$id" != "${2:-}" ] && break
        id=
        sleep 3
    done
    [ -n "$id" ] || stop "The build did not start. Look at https://github.com/$repository/actions"
    echo 'Building on GitHub. This takes several minutes. You may close this window, the build goes on.'
    echo "  $url"
    while [ "$status" != completed ]; do
        printf .
        sleep 10
        # A short network failure must not end the waiting.
        next=$(github "repos/$repository/actions/runs/$id" '"\(.status) \(.conclusion)"' 2> /dev/null) && read -r status result <<< "$next"
    done
    echo
    [ "$result" = success ] || stop "The build ended with '$result', so no new version was published.
Open this page to see why, or send the link to Claude:
$url"
}

show_website() { # commit
    local site id='' status result url
    load site "repos/$repository/pages" .html_url
    [ -n "$site" ] || return 0
    printf '\nWebsite: %s\n' "$site"
    read -r id status result url <<< "$(last_run "$site_workflow" "$1")"
    [ -n "$id" ] || return 0
    if [ "$status" != completed ]; then
        echo '  The newest website is still being published. Look again in a few minutes.'
    elif [ "$result" != success ]; then
        warn "The newest website was not published. See $url"
    fi
}

main() {
    [ -e .git ] || stop "This folder has no '.git' folder. Use the folder from Parapar-GitHub.zip, or one made with 'git clone'."
    local current remote private page address new_site='' pages upload='' head release published id status rest
    current=$(must_git rev-parse --abbrev-ref HEAD) || exit 1
    [ "$current" = "$branch" ] || stop "This folder is on the branch '$current'. Switch to '$branch', then run this again."
    remote=$(git_ config --get remote.origin.url)
    [[ $remote =~ github\.com[:/]([^/]+/[^/]+)$ ]] || stop "'origin' is not a GitHub repository."
    repository=${BASH_REMATCH[1]%.git}

    install_gh
    sign_in
    # This address of GitHub keeps the real email address out of the public history.
    identity=(-c "user.name=$login" -c "user.email=$account_id+$login@users.noreply.github.com")
    load private "repos/$repository" .private
    load page "repos/$repository" .html_url

    save_changes
    step "Getting the newest state of $repository"
    merge_github
    raise_version

    # Every file that was ever saved is uploaded, not only the current ones.
    must_git log HEAD --name-only --pretty=format: > "$temp/paths"
    check_paths < "$temp/paths"
    must_git log "origin/$branch..HEAD" -G "$secret_text" --extended-regexp --oneline > "$temp/leaks"
    [ ! -s "$temp/leaks" ] || stop "A saved change contains a password or key, so nothing was uploaded. Ask Claude to remove it from the history:
$(< "$temp/leaks")"

    address=${repository,,}
    address="https://${address%%/*}.github.io/${address#*/}/"
    if [ -f ".github/workflows/$site_workflow" ] && [ "$private" = false ]; then
        load pages "repos/$repository/pages" .html_url
        [ -n "$pages" ] || new_site=yes
    fi
    if ! git_ cat-file -e "origin/$branch:tools" 2> /dev/null; then
        printf '\nFirst upload to %s\n' "$page"
        if [ "$private" = true ]; then echo '  This repository is PRIVATE.'; else echo '  This repository is PUBLIC, so everyone can see the code.'; fi
        echo "  Version $(app_version), $(git_ ls-files | wc -l | tr -d ' ') files."
        [ -z "$new_site" ] || echo "  The website goes online for everyone at $address"
        echo
        is_yes "$(ask 'Upload? Type yes: ')" || { echo 'Stopped. Nothing was uploaded.'; return; }
    elif [ -n "$new_site" ]; then
        printf '\nThe website is not online yet. It would be public at %s\n' "$address"
        is_yes "$(ask 'Put it online? Type yes: ')" || new_site=
    fi
    [ "$private" = false ] || warn 'This repository is private, so visitors and the app cannot download new versions. Make it public in its Settings on GitHub.'

    store_signing_key
    # Before the upload, so that the upload itself publishes the website.
    if [ -n "$new_site" ]; then enable_website || new_site=; fi

    head=$(must_git rev-parse HEAD) || exit 1
    release="repos/$repository/releases/tags/v$(app_version)"
    [ "$head" = "$(git_ rev-parse "origin/$branch")" ] || upload=yes
    if [ -n "$new_site" ] && [ -z "$upload" ]; then start_workflow "$site_workflow"; fi
    load published "$release" .html_url
    if [ -n "$upload" ]; then
        step "Uploading to $repository"
        must_git push --quiet origin "HEAD:$branch"
        step 'Waiting for GitHub Actions'
        wait_for_build "$head"
    elif [ -n "$published" ]; then
        printf '\nNothing new to upload.\n'
    else
        # The code is there, but its build failed or never ran.
        step "Version $(app_version) is not published yet. Building it"
        read -r id status rest <<< "$(last_run "$workflow" "$head")"
        if [ -z "$id" ] || [ "$status" = completed ]; then start_workflow "$workflow"; else id=; fi
        wait_for_build "$head" "$id"
    fi

    load published "$release" .html_url
    [ -n "$published" ] || stop "Version $(app_version) is not on the release page. Look at $page/actions"
    printf '\n\033[32mDone. Everything is on GitHub. The newest version is %s.\033[0m\n  %s\n' "$(app_version)" "$published"
    printf '\nLinks that always give the newest version:\n'
    github "$release" '.assets[].name | select(startswith("Parapar-"))' | sed "s#^#  $page/releases/latest/download/#"
    show_website "$head"
}

# In a function and with this exit, Bash has read the whole file before the update replaces it.
main "$@"
exit
