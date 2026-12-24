# Pin a published GitHub asset only after the signed installer passed the Windows smoke test.
param(
    [Parameter(Mandatory)][string]$Report,
    [string]$Thumbprint = $(if ($env:COMMIT_BIRD_CERT_SHA1) { $env:COMMIT_BIRD_CERT_SHA1 } else { $env:MEETING_COPILOT_CERT_SHA1 })
)
$ErrorActionPreference = 'Stop'
$tested = Get-Content -LiteralPath $Report -Raw | ConvertFrom-Json
if ($Thumbprint -notmatch '^[0-9a-f]{40}$' -or $tested.publisher -ne $Thumbprint) {
    throw 'Expected a report for an installer signed by COMMIT_BIRD_CERT_SHA1.'
}
$version = [string]$tested.version
if ($version -notmatch '^\d+\.\d+\.\d+$' -or $tested.sha256 -cnotmatch '^[0-9a-f]{64}$' -or $tested.bytes -le 0) {
    throw 'Invalid Windows test report.'
}
$repository = 'gabrielmendes98/meeting-copilot'
$tag = "v$version"
$name = "CommitBird-$version-Setup.exe"
$url = "https://github.com/$repository/releases/download/$tag/$name"
$release = Invoke-RestMethod -Uri "https://api.github.com/repos/$repository/releases/tags/$tag" -MaximumRedirection 0
if ($release.draft -ne $false -or $release.prerelease -ne $false -or $release.tag_name -cne $tag) {
    throw "Expected the public, stable release $tag."
}
$assets = @($release.assets | Where-Object { $_.name -ceq $name -and $_.state -eq 'uploaded' })
if ($assets.Count -ne 1 -or $assets[0].browser_download_url -cne $url -or
    $assets[0].size -ne $tested.bytes -or $assets[0].digest -cne "sha256:$($tested.sha256)") {
    throw "No matching tested installer on GitHub for $tag."
}
$temp = Join-Path ([IO.Path]::GetTempPath()) ("commit-bird-" + [guid]::NewGuid() + '.exe')
try {
    Invoke-WebRequest -Uri $url -OutFile $temp -UseBasicParsing
    $signature = Get-AuthenticodeSignature -LiteralPath $temp
    if ((Get-FileHash -LiteralPath $temp -Algorithm SHA256).Hash -ne $tested.sha256 -or
        $signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $Thumbprint -or
        !$signature.TimeStamperCertificate) {
        throw 'The public download failed the digest, timestamp or publisher check.'
    }
} finally {
    if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp }
}
$path = Join-Path $PSScriptRoot '../site/src/content/windows-release.json'
$pin = [ordered]@{ version = $version; bytes = [long]$tested.bytes; sha256 = $tested.sha256 }
$json = ($pin | ConvertTo-Json) -replace '(?m)^ +(?=")', '    '
[IO.File]::WriteAllText($path, ($json -replace "`r`n", "`n") + "`n")
Write-Host "Verified $url. Rebuild the site without VITE_DOWNLOAD overrides."
