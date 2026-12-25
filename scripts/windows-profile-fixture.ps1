# Only for an empty, disposable Windows account. No credentials are seeded.
function New-InstallerProfileFixture([string]$Directory) {
    if (Test-Path -LiteralPath $Directory) { throw 'The test profile must be absent.' }
    $null = New-Item -ItemType Directory -Path $Directory -ErrorAction Stop
    $meeting = [guid]::NewGuid().ToString()
    $ticket = [guid]::NewGuid().ToString()
    $sample = @{
        'settings.json' = @{ OUTPUT_LANGUAGE = 'pt-BR'; OVERLAY_OPACITY = '90' }
        'saved-answers.json' = @(@{ id = [guid]::NewGuid().ToString(); savedAt = 1700000000000; text = 'Sample answer' })
        "meetings\$meeting.json" = @{
            id = $meeting; title = 'Install test'; startedAt = 1700000000000; endedAt = 1700000060000
            transcript = 'Synthetic meeting'; notes = 'Check the installer'
        }
        "tickets\$ticket.json" = @{
            id = $ticket; number = 1; workspace = 'personal'; status = 'todo'; revision = 1
            title = 'Sample task'; meetingId = $meeting; createdAt = 1700000060000; updatedAt = 1700000060000
        }
    }
    foreach ($name in 'tickets','meetings') {
        $null = New-Item -ItemType Directory -Path (Join-Path $Directory $name) -ErrorAction Stop
    }
    $hashes = @{}
    foreach ($name in $sample.Keys) {
        $file = Join-Path $Directory $name
        $json = ConvertTo-Json -InputObject $sample[$name] -Depth 5 -Compress
        [IO.File]::WriteAllText($file, $json, [Text.UTF8Encoding]::new($false))
        $hashes[$file] = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
    }
    return $hashes
}

function Assert-InstallerProfileFixture([hashtable]$Hashes) {
    if ($Hashes.Count -ne 4) { throw 'Incomplete profile fixture.' }
    foreach ($file in $Hashes.Keys) {
        if (!(Test-Path -LiteralPath $file -PathType Leaf) -or
            (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -cne $Hashes[$file]) {
            throw 'Setup or removal changed a seeded profile file.'
        }
    }
}
