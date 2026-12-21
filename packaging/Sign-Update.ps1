# PowerShell 7. Only the release signing step receives the environment secret.
param([Parameter(Mandatory)][string] $Version, [string] $Directory='dist')
$ErrorActionPreference='Stop'
if ($Version -cnotmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$') { throw 'Invalid version' }
$file=Get-Item -LiteralPath (Join-Path $Directory "iDock-$Version-Setup-x64.exe")
if ($file.Length -gt 256MB -or $file.Length -eq 0) { throw 'Invalid package size' }
$hash=(Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
$message=[Text.Encoding]::UTF8.GetBytes("iDock/win-x64/v1`n$Version`n$($file.Length)`n$hash")
$signer=[Security.Cryptography.ECDsa]::Create()
$private=$null
try {
    if (!$env:IDOCK_UPDATE_KEY) { throw 'IDOCK_UPDATE_KEY is not configured' }
    $private=[Convert]::FromBase64String($env:IDOCK_UPDATE_KEY)
    $env:IDOCK_UPDATE_KEY=$null
    $used=0
    $signer.ImportPkcs8PrivateKey($private,[ref]$used)
    $public=(Get-Content -LiteralPath "$PSScriptRoot/../src/update-key.spki" -Raw).Trim()
    if ($used -ne $private.Length -or [Convert]::ToBase64String($signer.ExportSubjectPublicKeyInfo()) -cne $public) {
        throw 'Signing key does not match the embedded public key'
    }
    $signature=[Convert]::ToBase64String($signer.SignData($message,[Security.Cryptography.HashAlgorithmName]::SHA256,
        [Security.Cryptography.DSASignatureFormat]::IeeeP1363FixedFieldConcatenation))
} finally {
    if ($private) { [Array]::Clear($private,0,$private.Length) }
    $signer.Dispose()
}
$record=[ordered]@{version=$Version;size=$file.Length;sha256=$hash;signature=$signature} |ConvertTo-Json -Compress
$body=(Get-Content -LiteralPath "$PSScriptRoot/RELEASE.md" -Raw).Trim()
if ($body.Contains('<!-- idock-update-v1 ')) {throw 'Duplicate update record'}
$body=$body.Replace('{VERSION}',$Version).Replace('{SHA256}',$hash)
$notes=Join-Path $Directory 'release-notes.md'
[IO.File]::WriteAllText([IO.Path]::GetFullPath($notes),"$body`n`n<!-- idock-update-v1 $record -->`n",[Text.UTF8Encoding]::new($false))
"Update record signed for $Version ($hash)"
