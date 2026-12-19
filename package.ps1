$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    $target = 'x86_64-pc-windows-msvc'
    cargo build --locked --release --target $target
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }

    $json = cargo metadata --locked --format-version 1 --filter-platform $target
    if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed' }
    $metadata = $json | ConvertFrom-Json
    $dist = Join-Path $PSScriptRoot 'dist'
    New-Item -ItemType Directory -Path $dist -Force | Out-Null

    # Include the dependency list and the license/notice files shipped with the crates.
    $notices = [Text.StringBuilder]::new()
    [void]$notices.AppendLine('FakeTypingSound - third-party notices (including build tools)')
    $texts = [Collections.Generic.Dictionary[string,int]]::new([StringComparer]::Ordinal)
    foreach ($pkg in $metadata.packages) {
        if (-not $pkg.source) { continue }
        $dir = Split-Path -Parent $pkg.manifest_path
        $licenses = Get-ChildItem -LiteralPath $dir -File | Where-Object {
            $_.Name -match '^(LICENSE|LICENCE|COPYING|NOTICE|COPYRIGHT)([._-].*)?$' -or $_.Name -eq $pkg.license_file
        }
        $references = foreach ($item in $licenses) {
            $text = [IO.File]::ReadAllText($item.FullName).Trim()
            if (-not $text) { continue }
            if (-not $texts.ContainsKey($text)) { $texts.Add($text, $texts.Count+1) }
            '[' + $texts[$text] + ']'
        }
        [void]$notices.AppendLine("$($pkg.name) $($pkg.version)  $($pkg.license)  $references")
    }
    foreach ($entry in ($texts.GetEnumerator() | Sort-Object Value)) {
        [void]$notices.AppendLine().AppendLine("[$($entry.Value)]").AppendLine($entry.Key)
    }
    $noticePath = Join-Path $dist 'THIRD-PARTY-NOTICES.txt'
    [IO.File]::WriteAllText($noticePath, $notices.ToString(), [Text.Encoding]::UTF8)
    $exe = Join-Path $dist 'FakeTypingSound.exe'
    $guide = Join-Path $dist 'README.md'
    Copy-Item -LiteralPath (Join-Path $metadata.target_directory "$target\release\FakeTypingSound.exe") -Destination $exe -Force
    Copy-Item -LiteralPath 'README.md' -Destination $guide -Force

    # Never include a user's local data directory, even when packaging in place.
    $zip = Join-Path $dist 'FakeTypingSound-Windows-x64.zip'
    Compress-Archive -LiteralPath $exe,$guide,$noticePath -DestinationPath $zip -Force
    Get-FileHash -Algorithm SHA256 -LiteralPath $zip,$exe
} finally {
    Pop-Location
}
