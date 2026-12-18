[CmdletBinding()]
param(
    [switch]$SkipBuild,
    [string]$OutputDirectory = 'dist'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Write-PackageText {
    param(
        [string]$Path,
        [string]$Content,
        [System.Text.Encoding]$Encoding
    )

    $windowsText = $Content -replace '\r?\n', "`r`n"
    [System.IO.File]::WriteAllText($Path, $windowsText, $Encoding)
}

function Resolve-WixExecutable {
    $command = Get-Command wix -ErrorAction SilentlyContinue
    if ($command -and $command.CommandType -ne 'Application') {
        $command = $null
    }
    if ($command) {
        return $command.Source
    }

    $fallback = Join-Path $env:USERPROFILE '.dotnet\tools\wix.exe'
    if (Test-Path -LiteralPath $fallback -PathType Leaf) {
        return $fallback
    }

    throw 'WiX was not found. Install the .NET SDK, then run "dotnet tool install --global wix --version 5.0.2" and "wix extension add -g WixToolset.UI.wixext/5.0.2".'
}

try {
    if ($env:OS -ne 'Windows_NT') {
        throw 'This packaging script requires Windows.'
    }

    $projectRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
    $manifestPath = Join-Path $projectRoot 'Cargo.toml'
    $manifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8
    $packageMatch = [regex]::Match($manifest, '(?ms)^\[package\]\s*(?<package>.*?)(?=^\[|\z)')
    $versionMatch = [regex]::Match($packageMatch.Groups['package'].Value, '(?m)^version\s*=\s*"([^"]+)"')
    $version = $versionMatch.Groups[1].Value
    if ([string]::IsNullOrWhiteSpace($version)) {
        throw "Cannot read a valid package version from $manifestPath."
    }
    if ($version -notmatch '^\d+\.\d+\.\d+(?:\.\d+)?$') {
        throw "MSI installers require a numeric version (major.minor.patch or major.minor.patch.build); '$version' in $manifestPath contains a non-numeric SemVer suffix or is otherwise invalid."
    }

    if (-not $SkipBuild) {
        if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
            throw 'Cargo was not found. Install the Rust MSVC toolchain and C++ Build Tools, then reopen the terminal.'
        }
        Push-Location -LiteralPath $projectRoot
        try {
            & cargo build --locked --release
            if ($LASTEXITCODE -ne 0) {
                throw "cargo build failed with exit code $LASTEXITCODE."
            }
        } finally {
            Pop-Location
        }
    }

    $targetRoot = Join-Path $projectRoot 'target'
    if ($env:CARGO_TARGET_DIR) {
        $targetRoot = $env:CARGO_TARGET_DIR
        if (-not [System.IO.Path]::IsPathRooted($targetRoot)) {
            $targetRoot = Join-Path $projectRoot $targetRoot
        }
    }
    $binaryPath = Join-Path $targetRoot 'release\game-accelerator.exe'
    if (-not (Test-Path -LiteralPath $binaryPath -PathType Leaf)) {
        throw "Release executable was not found: $binaryPath. Build the default Windows x64 target first."
    }

    # Verify the binary, rather than labelling an ARM or x86 build as x64.
    $binaryReader = [System.IO.BinaryReader]::new([System.IO.File]::OpenRead($binaryPath))
    try {
        if ($binaryReader.ReadUInt16() -ne 0x5A4D) {
            throw 'The release executable is not a Windows PE file.'
        }
        $binaryReader.BaseStream.Position = 0x3C
        $peOffset = $binaryReader.ReadUInt32()
        $binaryReader.BaseStream.Position = $peOffset
        if ($binaryReader.ReadUInt32() -ne 0x00004550 -or $binaryReader.ReadUInt16() -ne 0x8664) {
            throw 'The installer requires a Windows x64 executable.'
        }
    } finally {
        $binaryReader.Dispose()
    }

    $wixExe = Resolve-WixExecutable
    $wxsPath = Join-Path $projectRoot 'wix\main.wxs'
    $iconPath = Join-Path $projectRoot 'assets\app.ico'
    $licenseRtf = Join-Path $projectRoot 'wix\License.rtf'
    foreach ($required in @($wxsPath, $iconPath, $licenseRtf)) {
        if (-not (Test-Path -LiteralPath $required -PathType Leaf)) {
            throw "Required installer source was not found: $required"
        }
    }

    if ([string]::IsNullOrWhiteSpace($OutputDirectory)) {
        throw 'OutputDirectory must not be empty.'
    }
    $distRoot = $OutputDirectory
    if (-not [System.IO.Path]::IsPathRooted($distRoot)) {
        $distRoot = Join-Path $projectRoot $distRoot
    }
    $distRoot = [System.IO.Path]::GetFullPath($distRoot)
    New-Item -ItemType Directory -Path $distRoot -Force | Out-Null

    $installedExtensions = & $wixExe extension list -g
    if ($LASTEXITCODE -ne 0 -or -not (($installedExtensions -join "`n") -match 'WixToolset\.UI\.wixext')) {
        throw 'The WiX UI extension is not installed. Run "wix extension add -g WixToolset.UI.wixext/5.0.2" and retry.'
    }

    $msiName = "GameAccelerator-$version-windows-x64.msi"
    $msiPath = Join-Path $distRoot $msiName
    $wixArguments = @(
        'build',
        $wxsPath,
        '-arch', 'x64',
        '-ext', 'WixToolset.UI.wixext',
        '-d', "Version=$version",
        '-d', "BinaryPath=$binaryPath",
        '-d', "IconPath=$iconPath",
        '-d', "LicenseRtf=$licenseRtf",
        '-out', $msiPath,
        '-pdbtype', 'none'
    )
    & $wixExe @wixArguments
    if ($LASTEXITCODE -ne 0) {
        throw "wix build failed with exit code $LASTEXITCODE."
    }
    if (-not (Test-Path -LiteralPath $msiPath -PathType Leaf)) {
        throw "Installer was not created: $msiPath"
    }

    $ascii = [System.Text.Encoding]::ASCII
    $msiHash = (Get-FileHash -LiteralPath $msiPath -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-PackageText -Path "$msiPath.sha256" -Content ("$msiHash  $msiName`n") -Encoding $ascii
    Write-Host "Installer: $msiPath"
    Write-Host "SHA256: $msiHash"
} catch {
    Write-Error $_ -ErrorAction Continue
    exit 1
}
