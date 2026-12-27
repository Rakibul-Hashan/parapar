# Uploads the changes in this folder to GitHub, where Actions builds and publishes a new version.
# Started by "Update GitHub.bat". Works in Windows PowerShell 5.1 and PowerShell 7. Safe to run again.
[CmdletBinding()]
param()

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Root = Split-Path $PSScriptRoot -Parent
$Branch = 'main'
$Workflow = 'release.yml'
$SiteWorkflow = 'website.yml'
# A change in one of these needs a new version. The website and the documents do not.
$AppPaths = 'src', 'android', 'assets', 'build.rs', 'Cargo.toml', 'Cargo.lock'
$KeySecrets = 'ANDROID_KEYSTORE_BASE64', 'ANDROID_KEYSTORE_PASSWORD'
$SecretPath = '(\.(p12|pfx|jks|keystore|pem|key)|(^|/)(password\.txt|\.env(\.(local|production))?))$|(^|/)android-signing(/|$)'
$SecretText = 'BEGIN [A-Z ]*PRIVATE KEY|gh[pousr]_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{60}'
$MaxFileBytes = 95MB   # GitHub refuses files over 100 MB.

function Write-Step([string]$Text) { Write-Host "`n> $Text" -ForegroundColor Cyan }

# Runs a program and returns its exit code and output. Windows PowerShell 5.1 turns redirected
# error output into exceptions under 'Stop', so that is relaxed here and the exit code decides.
function Invoke-Captured([string]$Program, [string[]]$Arguments) {
    $ErrorActionPreference = 'Continue'
    $all = @(& $Program @Arguments 2>&1)
    $code = $LASTEXITCODE
    $out = @($all | Where-Object { $_ -isnot [System.Management.Automation.ErrorRecord] })
    $err = @($all | Where-Object { $_ -is [System.Management.Automation.ErrorRecord] })
    # PowerShell shows an empty error line as the name of this class.
    $errText = (($err -join "`n") -replace 'System\.Management\.Automation\.RemoteException', '').Trim()
    [pscustomobject]@{ Code = $code; Out = ($out -join "`n").TrimEnd(); Err = $errText }
}

function Invoke-GitCaptured([string[]]$Arguments) {
    $options = @('-C', $Root, '-c', "safe.directory=$($Root -replace '\\', '/')", '-c', 'core.quotepath=false',
        '-c', 'core.safecrlf=false', '-c', 'credential.helper=', '-c', 'credential.helper=!gh auth git-credential')
    Invoke-Captured 'git' ($options + $Arguments)
}

function Invoke-Git([string[]]$Arguments) {
    $result = Invoke-GitCaptured $Arguments
    if ($result.Code -ne 0) { throw "git $($Arguments[0]) failed:`n$($result.Err)`n$($result.Out)" }
    $result.Out
}

function Get-GitLines([string[]]$Arguments) { @((Invoke-Git $Arguments) -split "`n" | Where-Object { $_ }) }

function Test-Git([string[]]$Arguments) { (Invoke-GitCaptured $Arguments).Code -eq 0 }

# Returns the parsed answer, or $null when GitHub says that the thing does not exist.
function Get-GitHub([string]$Path) {
    $result = Invoke-Captured 'gh' @('api', $Path)
    if ($result.Code -eq 0) { return ($result.Out | ConvertFrom-Json) }
    if ($result.Err -match 'HTTP 404') { return $null }
    throw "GitHub did not answer for '$Path':`n$($result.Err)"
}

function Read-Utf8([string]$Path) { [IO.File]::ReadAllText($Path) }

function Write-Utf8([string]$Path, [string]$Text) {
    [IO.File]::WriteAllText($Path, $Text, (New-Object System.Text.UTF8Encoding $false))
}

function Install-Tool([string]$Command, [string]$PackageId, [string]$Page) {
    if (Get-Command $Command -ErrorAction SilentlyContinue) { return }
    if (-not (Get-Command 'winget' -ErrorAction SilentlyContinue)) {
        throw "'$Command' is missing. Install it from $Page, then run this again."
    }
    Write-Step "Installing $PackageId (Windows may ask for permission)"
    & winget install --id $PackageId --exact --source winget --accept-package-agreements --accept-source-agreements | Out-Host
    # An installer changes the saved PATH, not the one of this window.
    $env:Path = @(
        $env:Path
        [Environment]::GetEnvironmentVariable('Path', 'Machine')
        [Environment]::GetEnvironmentVariable('Path', 'User')
    ) -join ';'
    if (-not (Get-Command $Command -ErrorAction SilentlyContinue)) {
        throw "'$Command' is still missing. Install it from $Page, then run this again."
    }
}

# Returns the account, or $null when nobody is signed in or a permission is missing.
function Get-Account {
    $result = Invoke-Captured 'gh' @('api', '--include', 'user')
    if ($result.Code -ne 0) { return $null }
    $scopes = [regex]::Match($result.Out, '(?im)^X-Oauth-Scopes:(.*)$')
    # GitHub accepts a change of the build instructions only with the 'workflow' permission.
    # A token without this header has its permissions set in another way.
    if ($scopes.Success -and $scopes.Groups[1].Value.Trim() -and $scopes.Groups[1].Value -notmatch '\bworkflow\b') { return $null }
    ($result.Out -split '\r?\n\r?\n', 2)[1] | ConvertFrom-Json
}

function Connect-GitHub([string]$Repository) {
    $owner = $Repository.Split('/')[0]
    foreach ($attempt in 1..3) {
        $account = Get-Account
        if ($account) {
            $repo = Get-GitHub "repos/$Repository"
            if ($repo -and $repo.permissions.push) { return [pscustomobject]@{ Account = $account; Repo = $repo } }
            Write-Host "The GitHub account '$($account.login)' may not change $Repository." -ForegroundColor Yellow
        }
        if ($attempt -eq 3) { break }
        Write-Step "Sign in to GitHub as $owner in the browser"
        & gh auth login --hostname github.com --git-protocol https --web --scopes workflow | Out-Host
    }
    throw "Sign in to github.com as $owner in your browser, or let $owner add your account as a collaborator. Then run this again."
}

function Assert-NoSecret([string[]]$Paths) {
    $bad = @($Paths | Where-Object { $_ -match $SecretPath })
    if ($bad.Count -gt 0) { throw "This file must stay secret, so nothing was uploaded: $($bad[0])`nMove it out of this folder, then run this again." }
}

# Saves the changes in this folder and returns what the person says about them.
function Save-LocalChange([string[]]$Identity) {
    $changes = @(Get-GitLines @('status', '--porcelain', '--untracked-files=all'))
    if ($changes.Count -eq 0) { return '' }

    Write-Step "Changes in this folder: $($changes.Count)"
    $changes | Select-Object -First 15 | ForEach-Object { Write-Host "  $_" }
    if ($changes.Count -gt 15) { Write-Host "  and $($changes.Count - 15) more" }

    $paths = @(Get-GitLines @('ls-files', '--modified', '--others', '--exclude-standard'))
    Assert-NoSecret $paths
    # This runs before the commit, because a later commit does not remove a key from the history.
    $leak = Invoke-GitCaptured @('grep', '--untracked', '-l', '-I', '-E', $SecretText)
    if ($leak.Code -eq 0) { throw "This file contains a password or key, so nothing was uploaded:`n$($leak.Out)`nRemove it from the file, then run this again." }
    if ($leak.Code -ne 1) { throw "Could not check the files for passwords:`n$($leak.Err)" }
    foreach ($path in $paths) {
        $file = Get-Item -LiteralPath (Join-Path $Root $path) -Force -ErrorAction SilentlyContinue
        if ($file -and $file.Length -gt $MaxFileBytes) { throw "This file is too large for GitHub: $path" }
    }

    $summary = (Read-Host "`nWhat changed? One sentence, or just Enter").Trim()
    if (-not $summary) { $summary = 'Small improvements' }
    Invoke-Git @('add', '--all') | Out-Null
    # The text goes through a file, because Windows PowerShell breaks quotes in arguments.
    Save-Commit $Identity $summary
    $summary
}

function Save-Commit([string[]]$Identity, [string]$Message) {
    $file = [IO.Path]::GetTempFileName()
    try {
        Write-Utf8 $file $Message
        Invoke-Git ($Identity + @('commit', '--quiet', '--cleanup=whitespace', '--file', $file)) | Out-Null
    } finally { Remove-Item -LiteralPath $file -Force }
}

# Splits a change log into the text before the first version and one text for each version.
function Split-Changelog([string]$Text) {
    $parts = [regex]::Split($Text.TrimEnd(), '(?m)^(?=## \[)')
    $versions = @{}
    foreach ($part in $parts | Select-Object -Skip 1) { $versions[[regex]::Match($part, '^## \[([^\]]+)\]').Groups[1].Value] = $part.TrimEnd() }
    [pscustomobject]@{ Intro = $parts[0]; Versions = $versions }
}

# Two sides that both made a new version always conflict in the version number and at the top of
# the change log. This keeps the higher number and the notes of both. Returns whether that was all.
function Resolve-VersionConflict([string[]]$Files) {
    if (@($Files | Where-Object { $_ -notin 'Cargo.toml', 'Cargo.lock', 'CHANGELOG.md' }).Count -gt 0) { return $false }
    foreach ($name in $Files) {
        $path = Join-Path $Root $name
        if ($name -eq 'CHANGELOG.md') {
            $base, $ours, $theirs = 1..3 | ForEach-Object { Split-Changelog (Invoke-Git @('show', ":${_}:$name")) }
            $all = $ours.Versions.Clone()
            # The text on GitHub wins where it was changed there, because it may be published already.
            foreach ($version in $theirs.Versions.Keys) {
                if (-not $all.ContainsKey($version) -or $theirs.Versions[$version] -ne $base.Versions[$version]) { $all[$version] = $theirs.Versions[$version] }
            }
            $sorted = $all.Keys | Sort-Object { $parsed = $null; if ([version]::TryParse($_, [ref]$parsed)) { $parsed } else { [version]'9999.0' } } -Descending
            Write-Utf8 $path ($ours.Intro + (@($sorted | ForEach-Object { $all[$_] }) -join "`n`n") + "`n")
        } else {
            $text = [regex]::Replace((Read-Utf8 $path), '<{7}[^\n]*\nversion = "([\d.]+)"\r?\n={7}\r?\nversion = "([\d.]+)"\r?\n>{7}[^\n]*\n', {
                    param($match)
                    $highest = $match.Groups[1..2].Value | Sort-Object { [version]$_ } | Select-Object -Last 1
                    "version = `"$highest`"`n"
                })
            if ($text -match '(?m)^<{7} ') { return $false }
            Write-Utf8 $path $text
        }
        Invoke-Git @('add', '--', $name) | Out-Null
    }
    $true
}

function Merge-GitHub([string[]]$Identity) {
    Invoke-Git @('fetch', '--quiet', '--tags', 'origin', $Branch) | Out-Null
    $merge = Invoke-GitCaptured ($Identity + @('merge', '--no-edit', '--quiet', "origin/$Branch"))
    if ($merge.Code -eq 0) { return }
    $files = (Invoke-GitCaptured @('diff', '--name-only', '--diff-filter=U')).Out
    if ($files -and (Resolve-VersionConflict @($files -split "`n"))) {
        Invoke-Git ($Identity + @('commit', '--quiet', '--no-edit')) | Out-Null
        return
    }
    Invoke-GitCaptured @('merge', '--abort') | Out-Null
    throw "GitHub has changes in the same lines as this folder, so nothing was uploaded. Your changes are still here. Ask Claude to combine these files:`n$files`n$($merge.Err)"
}

function Get-AppVersion {
    $match = [regex]::Match((Read-Utf8 (Join-Path $Root 'Cargo.toml')), '(?m)^version = "(\d+)\.(\d+)\.(\d+)"')
    if (-not $match.Success) { throw 'Cargo.toml has no version like "1.2.3".' }
    [version]($match.Groups[1..3].Value -join '.')
}

# Raises the version when the app changed after the current version was published.
function Update-Version([string[]]$Identity, [string]$Summary) {
    $old = Get-AppVersion
    if (-not (Test-Git @('rev-parse', '--quiet', '--verify', "refs/tags/v$old"))) { return }
    if (Test-Git (@('diff', '--quiet', "v$old", 'HEAD', '--') + $AppPaths)) { return }

    $new = $old
    do { $new = [version]"$($new.Major).$($new.Minor).$($new.Build + 1)" } while (Test-Git @('rev-parse', '--quiet', '--verify', "refs/tags/v$new"))

    $items = if ($Summary) { @($Summary) } else { Get-GitLines (@('log', '--no-merges', '--format=%s', "v$old..HEAD", '--') + $AppPaths) }
    $entry = "## [$new] - $(Get-Date -Format 'yyyy-MM-dd')`n`n### Changed`n`n$(@($items | ForEach-Object { "- $_" }) -join "`n")`n`n"

    $edits = @(
        @{ Name = 'Cargo.toml'; Pattern = '(?m)^version = "[^"]+"'; Text = "version = `"$new`"" }
        @{ Name = 'Cargo.lock'; Pattern = '(?m)(?<=^name = "parapar"\r?\n)version = "[^"]+"'; Text = "version = `"$new`"" }
        @{ Name = 'CHANGELOG.md'; Pattern = '(?m)^(?=## \[)'; Text = $entry.Replace('$', '$$') }
    )
    foreach ($edit in $edits) {
        $file = Join-Path $Root $edit.Name
        $text = Read-Utf8 $file
        $pattern = [regex]$edit.Pattern
        if (-not $pattern.IsMatch($text)) { throw "Could not write version $new to $($edit.Name)." }
        Write-Utf8 $file $pattern.Replace($text, $edit.Text, 1)
    }
    Invoke-Git @('add', 'Cargo.toml', 'Cargo.lock', 'CHANGELOG.md') | Out-Null
    Save-Commit $Identity "Release $new"
    Write-Host "New version: $new (was $old)"
}

function Select-KeyFile {
    # The folder window opens only when the key is not in one of the usual places.
    foreach ($folder in (Join-Path $HOME 'Downloads'), (Join-Path (Split-Path $Root -Parent) 'android-signing')) {
        $file = Join-Path $folder 'parapar.p12'
        if ((Test-Path -LiteralPath $file) -and (Test-Path -LiteralPath (Join-Path $folder 'password.txt'))) { return $file }
    }
    Add-Type -AssemblyName System.Windows.Forms
    $owner = New-Object System.Windows.Forms.Form -Property @{ TopMost = $true }
    $dialog = New-Object System.Windows.Forms.OpenFileDialog -Property @{ Title = 'Choose parapar.p12 (Cancel = build without the Android app)'; Filter = 'Signing key|*.p12' }
    try {
        if ($dialog.ShowDialog($owner) -eq [System.Windows.Forms.DialogResult]::OK) { $dialog.FileName }
    } finally { $dialog.Dispose(); $owner.Dispose() }
}

# Stores the Android signing key as encrypted secrets of the repository. Actions can use
# them, but nobody can read them back.
function Set-SigningKey([string]$Repository) {
    $answer = Get-GitHub "repos/$Repository/actions/secrets?per_page=100"
    $names = @(if ($answer) { $answer.secrets | ForEach-Object { $_.name } })
    if (@($KeySecrets | Where-Object { $names -notcontains $_ }).Count -eq 0) { return }

    Write-Step 'The build needs the Android signing key once: parapar.p12, with password.txt in the same folder'
    $key = Select-KeyFile
    if (-not $key) { Write-Warning 'Without the key, the build cannot make a new Android app. You are asked again next time.'; return }
    $passwordFile = Join-Path (Split-Path $key -Parent) 'password.txt'
    if (-not (Test-Path -LiteralPath $passwordFile)) { throw "password.txt is not in the same folder as $key" }

    $file = [IO.Path]::GetTempFileName()
    try {
        $values = [Convert]::ToBase64String([IO.File]::ReadAllBytes($key)), (Read-Utf8 $passwordFile).Trim()
        Write-Utf8 $file "$($KeySecrets[0])='$($values[0])'`n$($KeySecrets[1])='$($values[1])'`n"
        $result = Invoke-Captured 'gh' @('secret', 'set', '--env-file', $file, '--repo', $Repository)
        if ($result.Code -ne 0) { throw "GitHub did not store the signing key:`n$($result.Err)" }
    } finally { Remove-Item -LiteralPath $file -Force }
    Write-Host 'Stored encrypted on GitHub. Keep your own copy in a safe place, outside this folder.'
}

function Get-Run([string]$Repository, [string]$Commit, [string]$File = $Workflow) {
    $answer = Get-GitHub "repos/$Repository/actions/workflows/$File/runs?head_sha=$Commit&per_page=1"
    if ($answer) { @($answer.workflow_runs) | Select-Object -First 1 }
}

function Start-Workflow([string]$Repository, [string]$File) {
    $start = Invoke-Captured 'gh' @('api', '-X', 'POST', "repos/$Repository/actions/workflows/$File/dispatches", '-f', "ref=$Branch")
    if ($start.Code -ne 0) { throw "GitHub could not start ${File}:`n$($start.Err)" }
}

# Turns on GitHub Pages. A failure here must not stop the upload of the app.
function Enable-Website([string]$Repository) {
    $result = Invoke-Captured 'gh' @('api', '-X', 'POST', "repos/$Repository/pages", '-f', 'build_type=workflow')
    if ($result.Code -eq 0 -or $result.Err -match 'HTTP 409') { return $true }
    Write-Warning "GitHub did not turn on the website: $($result.Err)`nTurn it on at https://github.com/$Repository/settings/pages with 'GitHub Actions' as the source."
    $false
}

# Shows where the website is, or why the newest one is not there.
function Show-Website([string]$Repository, [string]$Commit) {
    $site = Get-GitHub "repos/$Repository/pages"
    if (-not $site) { return }
    Write-Host "`nWebsite: $($site.html_url)"
    $run = Get-Run $Repository $Commit $SiteWorkflow
    if (-not $run) { return }
    if ($run.status -ne 'completed') { Write-Host '  The newest website is still being published. Look again in a few minutes.' }
    elseif ($run.conclusion -ne 'success') { Write-Warning "The newest website was not published. See $($run.html_url)" }
}

# Waits for the build and returns whether it succeeded.
function Wait-Build([string]$Repository, [string]$Commit, $After) {
    $run = $null
    foreach ($attempt in 1..20) {
        $run = Get-Run $Repository $Commit
        if ($run -and (-not $After -or $run.id -ne $After)) { break }
        $run = $null
        Start-Sleep -Seconds 3
    }
    if (-not $run) { throw "The build did not start. Look at https://github.com/$Repository/actions" }
    Write-Host "Building on GitHub. This takes several minutes. You may close this window, the build goes on."
    Write-Host "  $($run.html_url)"
    while ($run.status -ne 'completed') {
        Write-Host '.' -NoNewline
        Start-Sleep -Seconds 10
        # A short network failure must not end the waiting.
        try { $run = Get-GitHub "repos/$Repository/actions/runs/$($run.id)" } catch { Write-Verbose $_.Exception.Message }
    }
    Write-Host ''
    if ($run.conclusion -ne 'success') { throw "The build ended with '$($run.conclusion)', so no new version was published.`nOpen this page to see why, or send the link to Claude:`n$($run.html_url)" }
}

function Invoke-Update {
    # Git writes file names as UTF-8. Without a real console this cannot be set, and is not needed.
    try { [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false } catch { Write-Verbose $_.Exception.Message }

    Install-Tool 'git' 'Git.Git' 'https://git-scm.com/download/win'
    Install-Tool 'gh' 'GitHub.cli' 'https://cli.github.com'
    if (-not (Test-Path -LiteralPath (Join-Path $Root '.git'))) { throw "'$Root' has no '.git' folder. Use the folder from Parapar-GitHub.zip, or one made with 'git clone'." }
    $current = Invoke-Git @('rev-parse', '--abbrev-ref', 'HEAD')
    if ($current -ne $Branch) { throw "This folder is on the branch '$current'. Switch to '$Branch', then run this again." }
    if (-not ((Invoke-Git @('config', '--get', 'remote.origin.url')) -match 'github\.com[:/]([^/]+/[^/]+?)(\.git)?$')) { throw "'origin' is not a GitHub repository." }
    $repository = $Matches[1]

    $github = Connect-GitHub $repository
    $login = $github.Account.login
    # This address of GitHub keeps the real email address out of the public history.
    $identity = @('-c', "user.name=$login", '-c', "user.email=$($github.Account.id)+$login@users.noreply.github.com")

    $summary = Save-LocalChange $identity
    Write-Step "Getting the newest state of $repository"
    Merge-GitHub $identity
    Update-Version $identity $summary

    # Every file that was ever saved is uploaded, not only the current ones.
    Assert-NoSecret @(Get-GitLines @('log', 'HEAD', '--name-only', '--pretty=format:'))
    $leaks = @(Get-GitLines @('log', "origin/$Branch..HEAD", '-G', $SecretText, '--oneline'))
    if ($leaks.Count -gt 0) { throw "A saved change contains a password or key, so nothing was uploaded. Ask Claude to remove it from the history:`n$($leaks -join "`n")" }

    $hasSite = Test-Path -LiteralPath (Join-Path $Root ".github/workflows/$SiteWorkflow")
    # Pages needs a public repository on a free account.
    $newSite = $hasSite -and -not $github.Repo.private -and -not (Get-GitHub "repos/$repository/pages")
    $owner, $name = $repository.ToLowerInvariant().Split('/')
    if (-not (Test-Git @('cat-file', '-e', "origin/${Branch}:tools/update-github.ps1"))) {
        $kind = if ($github.Repo.private) { 'PRIVATE' } else { 'PUBLIC, so everyone can see the code' }
        Write-Host "`nFirst upload to $($github.Repo.html_url)" -ForegroundColor Yellow
        Write-Host "  This repository is $kind."
        Write-Host "  Version $(Get-AppVersion), $((Get-GitLines @('ls-files')).Count) files."
        if ($newSite) { Write-Host "  The website goes online for everyone at https://$owner.github.io/$name/" }
        if ((Read-Host "`nUpload? Type yes") -notin 'yes', 'y') { Write-Host 'Stopped. Nothing was uploaded.'; return }
    } elseif ($newSite) {
        Write-Host "`nThe website is not online yet. It would be public at https://$owner.github.io/$name/" -ForegroundColor Yellow
        $newSite = (Read-Host 'Put it online? Type yes') -in 'yes', 'y'
    }
    if ($github.Repo.private) { Write-Warning 'This repository is private, so visitors and the app cannot download new versions. Make it public in its Settings on GitHub.' }

    Set-SigningKey $repository
    # Before the upload, so that the upload itself publishes the website.
    if ($newSite) { $newSite = Enable-Website $repository }

    $version = Get-AppVersion
    $commit = Invoke-Git @('rev-parse', 'HEAD')
    $release = "repos/$repository/releases/tags/v$version"
    $upload = $commit -ne (Invoke-Git @('rev-parse', "origin/$Branch"))
    if ($newSite -and -not $upload) { Start-Workflow $repository $SiteWorkflow }
    if ($upload) {
        Write-Step "Uploading to $repository"
        Invoke-Git @('push', '--quiet', 'origin', "HEAD:$Branch") | Out-Null
        Write-Step 'Waiting for GitHub Actions'
        Wait-Build $repository $commit $null
    } elseif (Get-GitHub $release) {
        Write-Host "`nNothing new to upload."
    } else {
        # The code is there, but its build failed or never ran.
        Write-Step "Version $version is not published yet. Building it"
        $last = Get-Run $repository $commit
        $lastId = $null
        if ($last -and $last.status -eq 'completed') { $lastId = $last.id }
        if (-not $last -or $lastId) {
            Start-Workflow $repository $Workflow
        }
        Wait-Build $repository $commit $lastId
    }

    $published = Get-GitHub $release
    if (-not $published) { throw "Version $version is not on the release page. Look at $($github.Repo.html_url)/actions" }
    $page = $github.Repo.html_url
    Write-Host "`nDone. Everything is on GitHub. The newest version is $version." -ForegroundColor Green
    Write-Host "  $($published.html_url)"
    Write-Host "`nLinks that always give the newest version:"
    $published.assets | Where-Object { $_.name -like 'Parapar-*' } | ForEach-Object { Write-Host "  $page/releases/latest/download/$($_.name)" }
    if ($hasSite) { Show-Website $repository $commit }
}

try { Invoke-Update } catch {
    Write-Host "`nSTOPPED: $($_.Exception.Message)" -ForegroundColor Red
    Write-Verbose $_.ScriptStackTrace
    exit 1
}
