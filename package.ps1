param([switch]$BuildOnly)

$ErrorActionPreference = 'Stop'

function Assert-NoLocalPaths([string]$File, [string[]]$Prefixes) {
    # Use a one-to-one byte mapping so binary data cannot corrupt the search.
    $bytes = [Text.Encoding]::GetEncoding(28591)
    $image = $bytes.GetString([IO.File]::ReadAllBytes($File))
    foreach ($prefix in $Prefixes) {
        foreach ($encoding in @([Text.Encoding]::UTF8, [Text.Encoding]::Unicode)) {
            $needle = $bytes.GetString($encoding.GetBytes($prefix))
            if ($image.IndexOf($needle, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
                throw 'Local build path found in executable. Check RUSTFLAGS and CARGO_ENCODED_RUSTFLAGS.'
            }
        }
    }
    Write-Output 'Verified executable contains no local build prefixes (UTF-8 and UTF-16LE).'
}

Push-Location $PSScriptRoot
try {
    $target = 'x86_64-pc-windows-msvc'
    # Append target flags to the project's static CRT settings. Keep the real
    # paths in local compiler diagnostics, but out of the distributed binary.
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $roots = [ordered]@{
        '/_home' = $env:USERPROFILE
        '/_cargo' = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($cargoHome)
        '/_src' = $PSScriptRoot
    }
    $flags = @("'--remap-path-scope=object'")
    $prefixes = @()
    foreach ($root in $roots.GetEnumerator()) {
        foreach ($path in @($root.Value, $root.Value.Replace('\', '/'))) {
            $prefixes += $path
            $flags += "'''--remap-path-prefix=$path=$($root.Key)'''"
        }
    }
    $config = "target.$target.rustflags = [$($flags -join ',')]"
    cargo --config $config build --locked --release --target $target
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }

    $json = cargo metadata --locked --format-version 1 --filter-platform $target
    if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed' }
    $metadata = $json | ConvertFrom-Json
    $release = Join-Path $metadata.target_directory "$target\release\FakeTypingSound.exe"
    Assert-NoLocalPaths -File $release -Prefixes $prefixes
    if ($BuildOnly) { return }

    $dist = Join-Path $PSScriptRoot 'dist'
    New-Item -ItemType Directory -Path $dist -Force | Out-Null

    # State the project's version choice separately from the unmodified GPL text.
    $app = $metadata.packages | Where-Object { $_.id -eq $metadata.resolve.root }
    $licensePath = Join-Path $dist 'LICENSE.txt'
    $terms = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'LICENSE'))
    $license = @"
FakeTypingSound $($app.version)
SPDX-License-Identifier: $($app.license)
Source: $($app.repository)

FakeTypingSound is licensed under the GNU General Public License,
version 3 or (at your option) any later version, without any warranty.
See THIRD-PARTY-NOTICES.txt for third-party license terms.

$terms
"@
    [IO.File]::WriteAllText($licensePath, $license, [Text.Encoding]::UTF8)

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
    $guide = Join-Path $dist 'FakeTypingSound-Guide.png'
    if (!(Test-Path -LiteralPath $exe) -or (Get-FileHash -LiteralPath $release).Hash -ne (Get-FileHash -LiteralPath $exe).Hash) {
        Copy-Item -LiteralPath $release -Destination $exe -Force
    }
    Copy-Item -LiteralPath 'docs/FakeTypingSound-Guide.png' -Destination $guide -Force

    # Never archive the entire dist or docs directory, which may contain personal files.
    $zip = Join-Path $dist 'FakeTypingSound-Windows-x64.zip'
    Compress-Archive -LiteralPath $exe,$guide,$licensePath,$noticePath -DestinationPath $zip -Force
    Get-FileHash -Algorithm SHA256 -LiteralPath $zip,$exe
} finally {
    Pop-Location
}
