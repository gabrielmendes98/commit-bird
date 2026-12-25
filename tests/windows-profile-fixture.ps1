# No installer, user profile, network access or UI is needed for this check.
$ErrorActionPreference = 'Stop'
$scripts = Join-Path $PSScriptRoot '..\scripts'
$errors = $null
$null = [Management.Automation.Language.Parser]::ParseFile(
    (Join-Path $scripts 'test-windows-installer.ps1'), [ref]$null, [ref]$errors)
if ($errors) { throw $errors[0] }
. (Join-Path $scripts 'windows-profile-fixture.ps1')

$root = [IO.Directory]::CreateTempSubdirectory('commit-bird-install-test-')
try {
    $data = Join-Path $root.FullName 'Commit Bird'
    $files = New-InstallerProfileFixture $data
    Assert-InstallerProfileFixture $files
    $answers = Get-Content -LiteralPath (Join-Path $data 'saved-answers.json') -Raw
    if (!$answers.StartsWith('[')) { throw 'Expected an answer list.' }
    foreach ($file in $files.Keys) {
        $null = Get-Content -LiteralPath $file -Raw | ConvertFrom-Json
    }
    $blocked = $false
    try { New-InstallerProfileFixture $data } catch { $blocked = $_.Exception.Message -eq 'The test profile must be absent.' }
    if (!$blocked) { throw 'An existing profile was accepted.' }
    Assert-InstallerProfileFixture $files

    $setting = Join-Path $data 'settings.json'
    foreach ($change in 'modify','remove') {
        if ($change -eq 'modify') {
            Add-Content -LiteralPath $setting -Value 'changed'
        } else {
            Remove-Item -LiteralPath $setting
        }
        $blocked = $false
        try { Assert-InstallerProfileFixture $files } catch {
            $blocked = $_.Exception.Message -eq 'Setup or removal changed a seeded profile file.'
        }
        if (!$blocked) { throw "Missed the $change case." }
    }
    Write-Host 'Profile fixture passed initial, existing, modified and missing file checks.'
} finally {
    $parent = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\','/')
    if ($root.Parent.FullName -ne $parent -or !$root.Name.StartsWith('commit-bird-install-test-')) {
        throw 'Unexpected fixture root.'
    }
    Remove-Item -LiteralPath $root.FullName -Recurse -Force
}
