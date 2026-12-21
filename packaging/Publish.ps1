# Publish only the verified installer. Preserve the previous asset until the replacement passes.
param([Parameter(Mandatory)][string]$Version,[switch]$Replace)
$ErrorActionPreference='Stop'
$repo='LeeeeCm/iDock'
$api="repos/$repo"
$name="iDock-$Version-Setup-x64.exe"
$file=Join-Path $PWD "dist/$name"
$notes=Join-Path $PWD 'dist/release-notes.md'
$checks=(Resolve-Path 'tests/bin/Release/net8.0-windows/DockChecks.exe').Path
if($env:GITHUB_REPOSITORY -cne $repo -or $env:GITHUB_REF -ne 'refs/heads/main' -or
   $env:GITHUB_EVENT_NAME -ne 'workflow_dispatch' -or $Version -notmatch '^\d+\.\d+\.\d+$' -or
   $env:GITHUB_SHA -cne (git rev-parse HEAD)) { throw 'Unexpected deployment context' }

function Invoke-GitHub {
    $result=gh @args
    if ($LASTEXITCODE) { throw "GitHub command failed ($LASTEXITCODE)" }
    return $result
}
function Read-Api([string]$Path) { (Invoke-GitHub api "$api/$Path" | Out-String) | ConvertFrom-Json }
function Test-Package([string]$Path) {
    & $checks --verify-update $Version $notes $Path
    if($LASTEXITCODE){throw 'Installer signature invalid'}
}
function Rename-Asset($Asset,[string]$NewName) {
    $null=Invoke-GitHub api -X PATCH "$api/releases/assets/$($Asset.id)" -f "name=$NewName"
}
function Assert-SameHead {
    if((Read-Api 'git/ref/heads/main').object.sha -cne $env:GITHUB_SHA){throw 'main has changed, dispatch the new revision'}
}

Test-Package $file
Assert-SameHead
$checksum=(Get-FileHash $file).Hash.ToLowerInvariant()
$releases=@(Read-Api 'releases?per_page=100')
$existing=$releases | Where-Object tag_name -eq $Version
if ($existing -and !$Replace){throw 'Release already exists. Explicit replacement required.'}
if (!$existing -and $Replace){throw 'No such release to replace'}
if ($releases.Count -gt 0) {
    $latest=Read-Api 'releases/latest'
    if (!$Replace -and [version]$Version -le [version]$latest.tag_name) {throw 'Version must increase'}
}
if($existing) {
    if ($existing.id -ne $latest.id -or $existing.immutable -or $existing.assets.Count -ne 1 -or
        $existing.assets[0].name -cne $name -or $existing.assets[0].state -ne 'uploaded') {
        throw 'Expected the current editable release with exactly one installer'
    }
    $prior=$existing.assets[0]
    $oldTag=(Read-Api "git/ref/tags/$Version").object.sha
    if($oldTag -ne $env:GITHUB_SHA -and (Read-Api "compare/$oldTag...$env:GITHUB_SHA").status -ne 'ahead'){
        throw 'Tag is not an ancestor of the release commit'
    }
    $staged="candidate-$env:GITHUB_RUN_ID-$env:GITHUB_RUN_ATTEMPT.exe"
    Copy-Item -LiteralPath $file -Destination "dist/$staged"
    Invoke-GitHub release upload $Version "dist/$staged"
    $candidate=(Read-Api "releases/$($existing.id)").assets | Where-Object name -eq $staged
    $oldRenamed=$false
    $candidateRenamed=$false
    $edited=$false
    try {
        if(!$candidate -or $candidate.digest -ne "sha256:$checksum"){throw 'Upload mismatch'}
        Invoke-GitHub release download $Version -p $staged -O dist/candidate.download
        Test-Package 'dist/candidate.download'
        Assert-SameHead
        if ((Read-Api "git/ref/tags/$Version").object.sha -ne $oldTag){throw 'Release tag moved'}
        Rename-Asset $prior "previous-$env:GITHUB_RUN_ID.exe"
        $oldRenamed=$true
        Rename-Asset $candidate $name
        $candidateRenamed=$true
        Invoke-GitHub release edit $Version --notes-file $notes --latest
        $edited=$true
        if ($oldTag -ne $env:GITHUB_SHA) {
            $null=Invoke-GitHub api -X PATCH "$api/git/refs/tags/$Version" -f "sha=$env:GITHUB_SHA" -F force=false
        }
    } catch {
        if($edited){
            $existing.body|Set-Content dist/previous.md -Encoding utf8NoBOM
            Invoke-GitHub release edit $Version --notes-file dist/previous.md
        }
        if($candidateRenamed){Rename-Asset $candidate $staged}
        if($oldRenamed){Rename-Asset $prior $name}
        if($candidate){$null=Invoke-GitHub api -X DELETE "$api/releases/assets/$($candidate.id)"}
        throw
    }
} else {
    Invoke-GitHub release create $Version $file --target $env:GITHUB_SHA --title "iDock $Version" --notes-file $notes --draft
    $draft=Read-Api 'releases?per_page=100' | Where-Object tag_name -eq $Version
    if(!$draft.draft -or $draft.assets.Count -ne 1 -or $draft.assets[0].digest -ne "sha256:$checksum"){throw 'Draft upload mismatch'}
    Invoke-GitHub release edit $Version --draft=false --latest
}

# Fetch the public URL without a token, just like an installed client.
for ($i=1;$i -le 12;$i++){
    try {
        & $checks --verify-online $Version
        if ($LASTEXITCODE){throw 'Release index not ready'}
        Invoke-WebRequest "https://github.com/$repo/releases/download/$Version/$name" -OutFile 'dist/public.download' -TimeoutSec 180
        Test-Package 'dist/public.download'
        if ((Read-Api "git/ref/tags/$Version").object.sha -ne $env:GITHUB_SHA){throw 'Release tag mismatch'}
        break
    } catch {
        if($i -eq 12){throw}
        Start-Sleep -Seconds 10
    }
}
if($existing){$null=Invoke-GitHub api -X DELETE "$api/releases/assets/$($prior.id)"}
$final=Read-Api 'releases/latest'
if($final.tag_name -ne $Version -or $final.assets.Count -ne 1 -or $final.assets[0].name -cne $name -or
    $final.assets[0].digest -ne "sha256:$checksum"){throw 'Final public asset check failed'}
"Verified $($final.html_url) $checksum"
