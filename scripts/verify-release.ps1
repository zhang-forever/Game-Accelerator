[CmdletBinding()]
param(
    [string]$OutputDirectory = 'dist',
    [switch]$PackagesOnly
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$manifest = Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw -Encoding UTF8
$package = [regex]::Match($manifest, '(?ms)^\[package\]\s*(.*?)(?=^\[|\z)').Groups[1].Value
if ($package -notmatch '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"\s*$') {
    throw 'Expected a numeric MSI release version in Cargo.toml.'
}
$baseName = "GameAccelerator-$($Matches[1])-windows-x64"
if (-not [System.IO.Path]::IsPathRooted($OutputDirectory)) {
    $OutputDirectory = Join-Path $root $OutputDirectory
}
$dist = [System.IO.Path]::GetFullPath($OutputDirectory)
$portable = Join-Path $dist 'GameAccelerator'

# Check both the digest and the filename that users pass to sha256sum -c.
$checksums = foreach ($name in @("$baseName.zip", "$baseName.msi")) {
    $path = Join-Path $dist $name
    if ((Get-Item -LiteralPath $path).Length -eq 0) {
        throw "Empty package: $name"
    }
    $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    $line = "$hash  $name"
    $sidecar = Get-Content -LiteralPath "$path.sha256" -Raw -Encoding ASCII
    if ([string]::IsNullOrWhiteSpace($sidecar) -or $sidecar.TrimEnd() -cne $line) {
        throw "SHA256 or filename mismatch for $name."
    }
    $line
}

# Check the archive in place, without extracting it or touching portable data.
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::OpenRead((Join-Path $dist "$baseName.zip"))
try {
    $names = @('game-accelerator.exe', 'Start.cmd', 'Diagnostics.cmd', '使用说明.txt')
    if ($zip.Entries.Count -ne ($names.Count + 1)) {
        throw 'Unexpected portable ZIP contents. Only distribution files are allowed.'
    }
    $inner = foreach ($name in $names) {
        $entry = $zip.GetEntry("GameAccelerator/$name")
        if (-not $entry -or $entry.Length -eq 0) {
            throw "Missing or empty ZIP entry: $name"
        }
        $stream = $entry.Open()
        try {
            $hash = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash.ToLowerInvariant()
        } finally {
            $stream.Dispose()
        }
        if ($name -eq 'game-accelerator.exe') {
            $exe = Join-Path $portable $name
            if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne $hash) {
                throw 'The standalone EXE differs from the portable EXE.'
            }
            if (-not $PackagesOnly) {
                $checksums += "$hash  $name"
            }
        }
        "$hash  $name"
    }
    $sums = $zip.GetEntry('GameAccelerator/SHA256SUMS.txt')
    if (-not $sums) {
        throw 'Missing SHA256SUMS.txt in portable ZIP.'
    }
    $reader = [System.IO.StreamReader]::new($sums.Open(), [System.Text.Encoding]::UTF8)
    try {
        $actual = $reader.ReadToEnd().TrimEnd() -replace '\r\n', "`n"
        if ($actual -cne ($inner -join "`n")) {
            throw 'The portable ZIP does not match its internal SHA256SUMS.txt.'
        }
    } finally {
        $reader.Dispose()
    }
} finally {
    $zip.Dispose()
}

# Keep the ZIP's internal manifest separate from downloadable release assets.
$outputPath = Join-Path $dist 'SHA256SUMS.txt'
[System.IO.File]::WriteAllLines($outputPath, [string[]]$checksums, [System.Text.Encoding]::ASCII)
Write-Host "Verified $baseName packages. Release checksums: $outputPath"
$baseName
