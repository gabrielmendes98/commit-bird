# Run in a disposable Windows desktop or fresh hosted Windows runner.
[CmdletBinding(DefaultParameterSetName = 'Signed')]
param(
    [Parameter(Mandatory)][string]$Installer,
    [Parameter(ParameterSetName = 'Signed')][string]$Thumbprint = $env:COMMIT_BIRD_CERT_SHA1,
    [Parameter(ParameterSetName = 'Preview', Mandatory)][switch]$UnsignedPreview,
    [Parameter(ParameterSetName = 'Preview')][switch]$ExerciseReinstall
)
$ErrorActionPreference = 'Stop'
$setup = Get-Item -LiteralPath $Installer
$version = $setup.VersionInfo.FileVersion
if ($version -notmatch '^\d+\.\d+\.\d+$' -or $setup.Name -cne "CommitBird-$version-Setup.exe") {
    throw 'Expected the versioned Commit Bird installer.'
}
function Assert-Publisher([string]$Path) {
    $signature = Get-AuthenticodeSignature -LiteralPath $Path
    if ($UnsignedPreview) {
        if ($signature.Status -ne 'NotSigned') { throw "Unexpected signature in preview mode on $Path" }
        return
    }
    if ($Thumbprint -notmatch '^[0-9a-f]{40}$' -or $signature.Status -ne 'Valid' -or
        $signature.SignerCertificate.Thumbprint -ne $Thumbprint -or !$signature.TimeStamperCertificate) {
        throw "Expected a valid timestamped signature from the configured publisher on $Path (status $($signature.Status))."
    }
}

function Invoke-TestProcess([string]$Path, [string]$Arguments) {
    $process = Start-Process -FilePath $Path -ArgumentList $Arguments -PassThru -WindowStyle Hidden
    if (!$process.WaitForExit(90000)) {
        $process.Kill()
        throw "Timed out waiting for $Path"
    }
    if ($process.ExitCode -ne 0) { throw "$Path failed with exit code $($process.ExitCode)" }
}

Assert-Publisher $setup.FullName
$digest = (Get-FileHash -LiteralPath $setup.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
$folder = Join-Path $env:LOCALAPPDATA 'Programs\Commit Bird'
$app = Join-Path $folder 'commit-bird.exe'
$uninstall = Join-Path $folder 'Uninstall.exe'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Commit Bird.lnk'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\CommitBird'
foreach ($item in $folder, $shortcut, $key) {
    if (Test-Path -LiteralPath $item) { throw "Use a clean Windows profile. Already present at $item" }
}
if (Get-Process -Name commit-bird -ErrorAction SilentlyContinue) { throw 'Commit Bird is already running.' }

function Test-InstallCycle([bool]$Repair) {
    Invoke-TestProcess $setup.FullName '/S'
    Assert-Publisher $uninstall
    try {
        Assert-Publisher $app
        if ($Repair) {
            # Only the icon from our own clean installation is removed.
            $icon = Join-Path $folder 'commit-bird.ico'
            $original = (Get-FileHash -LiteralPath $icon -Algorithm SHA256).Hash
            Assert-InstallerProfileFixture $fixture
            Remove-Item -LiteralPath $icon
            Invoke-TestProcess $setup.FullName '/S'
            Assert-Publisher $uninstall
            Assert-Publisher $app
            if ((Get-FileHash -LiteralPath $icon -Algorithm SHA256).Hash -cne $original) {
                throw 'Repair did not restore the installed icon.'
            }
            Assert-InstallerProfileFixture $fixture
        }
        $entry = Get-ItemProperty -LiteralPath $key
        if ($entry.DisplayName -cne 'Commit Bird' -or $entry.DisplayVersion -ne $version -or $entry.UninstallString -ne ('"' + $uninstall + '"')) {
            throw 'Incorrect Windows uninstall entry.'
        }
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
        if ($link.TargetPath -ne $app -or !(Test-Path -LiteralPath (Join-Path $folder 'commit-bird.ico'))) {
            throw 'Missing Start menu shortcut or application icon.'
        }
        $cursor = Join-Path $folder 'cursor-helper'
        Push-Location -LiteralPath $cursor
        try {
            & (Join-Path $cursor 'node.exe') -e 'const s = require("@cursor/sdk"); if (typeof s.Agent.create !== "function" || !s.JsonlLocalAgentStore) process.exit(1)'
            if ($LASTEXITCODE -ne 0) { throw 'The packaged Cursor SDK failed to load.' }
            & (Join-Path $cursor 'node.exe') (Join-Path $PSScriptRoot 'helper-inventory.cjs') $cursor
            if ($LASTEXITCODE -ne 0) { throw 'Installed runtime inventory failed verification.' }
        } finally {
            Pop-Location
        }
        # Fixed sample data. No credentials, microphone or live meeting.
        $shot = Join-Path $env:TEMP ("commit-bird-" + [guid]::NewGuid() + '.png')
        Invoke-TestProcess $app "--shot ONBOARD-ASSISTANT --size 960x640 --out `"$shot`""
        if ((Get-Item -LiteralPath $shot).Length -lt 5000) { throw 'Onboarding failed to render.' }
        Remove-Item -LiteralPath $shot
        if ($ExerciseReinstall) { Assert-InstallerProfileFixture $fixture }
    } finally {
        Invoke-TestProcess $uninstall '/S'
    }
    # NSIS relaunches the uninstaller from a temporary folder.
    $deadline = [DateTime]::UtcNow.AddSeconds(30)
    do {
        $left = @($folder, $shortcut, $key | Where-Object { Test-Path -LiteralPath $_ })
        if ($left.Count -eq 0) { break }
        Start-Sleep -Milliseconds 250
    } while ([DateTime]::UtcNow -lt $deadline)
    if ($left.Count) { throw "Uninstall left behind $left" }
    if ($ExerciseReinstall) { Assert-InstallerProfileFixture $fixture }
}

if ($ExerciseReinstall) {
    . (Join-Path $PSScriptRoot 'windows-profile-fixture.ps1')
    $roaming = [Environment]::GetFolderPath('ApplicationData')
    if (!$roaming) { throw 'The disposable profile requires a roaming data folder.' }
    $fixture = New-InstallerProfileFixture (Join-Path $roaming 'Commit Bird')
    Test-InstallCycle $true
    Test-InstallCycle $false
    Write-Host 'Repair and reinstall passed. Both removals preserved four synthetic profile files.'
} else {
    Test-InstallCycle $false
}
if ((Get-FileHash -LiteralPath $setup.FullName).Hash -ne $digest) { throw 'Installer changed during the test.' }
if (!$UnsignedPreview) {
    [ordered]@{ version = $version; bytes = $setup.Length; sha256 = $digest; publisher = $Thumbprint } |
        ConvertTo-Json | Set-Content -LiteralPath ($setup.FullName + '.tested.json') -Encoding ascii
}
Write-Host "Install, shortcut, onboarding and uninstall passed for $($setup.Name) ($digest)"
