<#
.SYNOPSIS
Builds PortaCap.exe, optionally signs it, and packs it into a zip people can download.

.DESCRIPTION
The Windows counterpart of packaging\macos\bundle.sh. The zip is
dist\PortaCap-<version>-windows-x64.zip and holds one folder with PortaCap.exe, both licence
files and the list of open source libraries built into the app. PortaCap needs no installer:
unzip it anywhere and start PortaCap.exe.

The script builds with the C runtime linked into the program, so people need no Visual C++
Redistributable; every other DLL the program asks for comes with Windows (checked on
Windows 11). This build goes to target\x86_64-pc-windows-msvc, so it does not disturb the
everyday build in target\release.

The version in the file name is read from the program itself, which gets it from Cargo.toml.

.PARAMETER Binary
Pack this already built portacap.exe instead of building one. You get a warning if it still
needs the Visual C++ runtime.

.PARAMETER OutputDirectory
Where the zip goes. Default: dist in the repository.

.PARAMETER SigningIdentity
Code signing certificate. Default: the PORTACAP_SIGNING_IDENTITY environment variable.
Empty or "-" means unsigned (Windows SmartScreen then warns the first time people start the
app). Otherwise one of:
  - the 40 digit SHA-1 thumbprint of a certificate in your certificate store,
  - the path of a .pfx file (password in PORTACAP_SIGNING_PASSWORD),
  - the subject name of a certificate in your certificate store.
Needs signtool.exe from the Windows SDK.

.PARAMETER TimestampUrl
Time stamp server, so the signature stays valid after the certificate expires. Default: the
PORTACAP_TIMESTAMP_URL environment variable, or DigiCert's server.

.EXAMPLE
powershell -ExecutionPolicy Bypass -File packaging\windows\bundle.ps1

.EXAMPLE
packaging\windows\bundle.ps1 -SigningIdentity 0123456789abcdef0123456789abcdef01234567
#>
[CmdletBinding()]
param(
    [string]$Binary,
    [string]$OutputDirectory,
    [string]$SigningIdentity = $env:PORTACAP_SIGNING_IDENTITY,
    [string]$TimestampUrl = $env:PORTACAP_TIMESTAMP_URL
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

$rustTarget = 'x86_64-pc-windows-msvc'
$repositoryRoot = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)

# Runs a program and stops the script if it fails. Windows PowerShell turns a program's
# error output into errors when the caller redirects it; cargo reports progress there, so
# only the exit code counts.
function Invoke-Program([string]$Program, [string[]]$Arguments) {
    $ErrorActionPreference = 'Continue'
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$(Split-Path -Leaf $Program) failed with exit code $LASTEXITCODE"
    }
}

# A path as the caller meant it: relative paths start at the current folder.
function Resolve-CallerPath([string]$Path) {
    return $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path)
}

function Build-ReleaseBinary {
    $targetDirectory = Join-Path $repositoryRoot 'target'
    if ($env:CARGO_TARGET_DIR) {
        $targetDirectory = $env:CARGO_TARGET_DIR
    }
    $previousFlags = $env:RUSTFLAGS
    Push-Location $repositoryRoot
    try {
        # Static C runtime. With --target, these flags apply to the app and its libraries
        # only, not to build scripts and procedural macros.
        $env:RUSTFLAGS = "$previousFlags -C target-feature=+crt-static".Trim()
        $targetDirectory = Resolve-CallerPath $targetDirectory
        Invoke-Program 'cargo' @('build', '--release', '--locked', '-p', 'portacap-app',
            '--target', $rustTarget, '--target-dir', $targetDirectory) | Out-Host
    } finally {
        $env:RUSTFLAGS = $previousFlags
        Pop-Location
    }
    return Join-Path $targetDirectory "$rustTarget\release\portacap.exe"
}

# True when the program asks Windows for the Visual C++ runtime DLL, which a clean PC may
# not have. The DLL names a program imports are stored in it as plain text.
function Test-NeedsVisualCppRuntime([string]$Path) {
    $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($Path))
    return $text.IndexOf('vcruntime140', [StringComparison]::OrdinalIgnoreCase) -ge 0
}

# The version built into the program; also proves the version information is there.
function Get-ProgramVersion([string]$Path) {
    $information = (Get-Item -LiteralPath $Path).VersionInfo
    if ($information.ProductName -ne 'PortaCap' -or -not $information.ProductVersion) {
        throw "$Path has no PortaCap version information; is it a portacap.exe built from this repository?"
    }
    return $information.ProductVersion
}

# signtool.exe from the PATH, or the newest one in the Windows SDK.
function Find-SignTool {
    $onPath = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($onPath) { return $onPath.Source }
    $pattern = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin\*\x64\signtool.exe'
    $newest = Get-ChildItem -Path $pattern -ErrorAction SilentlyContinue |
        Sort-Object { [version]$_.Directory.Parent.Name } -Descending |
        Select-Object -First 1
    if (-not $newest) {
        throw 'signing was asked for, but signtool.exe was not found; install the Windows SDK'
    }
    return $newest.FullName
}

# The signtool arguments that pick the certificate.
function Get-CertificateArguments([string]$Identity) {
    if ($Identity -match '^[0-9a-fA-F]{40}$') {
        return @('/sha1', $Identity)
    }
    if ($Identity -like '*.pfx') {
        $certificatePath = Resolve-CallerPath $Identity
        if (-not (Test-Path -LiteralPath $certificatePath)) {
            throw "no certificate file at $certificatePath"
        }
        $arguments = @('/f', $certificatePath)
        if ($env:PORTACAP_SIGNING_PASSWORD) {
            $arguments += @('/p', $env:PORTACAP_SIGNING_PASSWORD)
        }
        return $arguments
    }
    return @('/n', $Identity)
}

function Add-Signature([string]$Path, [string]$Identity, [string]$TimestampServer) {
    $signTool = Find-SignTool
    $arguments = @('sign', '/fd', 'sha256', '/tr', $TimestampServer, '/td', 'sha256') +
        (Get-CertificateArguments $Identity) + @($Path)
    Invoke-Program $signTool $arguments
    Invoke-Program $signTool @('verify', '/pa', $Path)
}

# Zips the files into one folder inside the archive. Compress-Archive in Windows PowerShell
# writes backslashes into entry names, which other systems' unzip tools mishandle.
function New-ReleaseZip([string]$ZipPath, [string]$FolderName, [string]$SourceDirectory) {
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    if (Test-Path -LiteralPath $ZipPath) { Remove-Item -LiteralPath $ZipPath -Force }
    $archive = [IO.Compression.ZipFile]::Open($ZipPath, 'Create')
    try {
        foreach ($file in Get-ChildItem -LiteralPath $SourceDirectory -File | Sort-Object Name) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive, $file.FullName, "$FolderName/$($file.Name)", 'Optimal')
        }
    } finally {
        $archive.Dispose()
    }
}

$isBuiltHere = -not $Binary
if ($isBuiltHere) {
    $binaryPath = Build-ReleaseBinary
} else {
    $binaryPath = Resolve-CallerPath $Binary
}
if (-not (Test-Path -LiteralPath $binaryPath -PathType Leaf)) {
    throw "no program at $binaryPath"
}
if (Test-NeedsVisualCppRuntime $binaryPath) {
    if ($isBuiltHere) { throw "$binaryPath still needs VCRUNTIME140.dll; static linking failed" }
    Write-Warning "$binaryPath needs the Visual C++ Redistributable (VCRUNTIME140.dll) on the user's PC"
}

if (-not $OutputDirectory) { $OutputDirectory = Join-Path $repositoryRoot 'dist' }
$outputPath = Resolve-CallerPath $OutputDirectory
$version = Get-ProgramVersion $binaryPath
$packageName = "PortaCap-$version-windows-x64"
$stagingPath = Join-Path $outputPath $packageName
$zipPath = Join-Path $outputPath "$packageName.zip"

if (Test-Path -LiteralPath $stagingPath) { Remove-Item -LiteralPath $stagingPath -Recurse -Force }
New-Item -ItemType Directory -Force -Path $stagingPath | Out-Null
try {
    $stagedProgram = Join-Path $stagingPath 'PortaCap.exe'
    Copy-Item -LiteralPath $binaryPath -Destination $stagedProgram
    foreach ($license in 'LICENSE-MIT', 'LICENSE-APACHE') {
        Copy-Item -LiteralPath (Join-Path $repositoryRoot $license) -Destination $stagingPath
    }
    $libraryList = Join-Path $repositoryRoot 'crates\portacap-app\resources\third_party_licenses-windows.tsv'
    Copy-Item -LiteralPath $libraryList -Destination (Join-Path $stagingPath 'THIRD_PARTY_LICENSES.tsv')

    # The staged copy is signed, so the build output stays as cargo left it.
    if ($SigningIdentity -and $SigningIdentity -ne '-') {
        if (-not $TimestampUrl) { $TimestampUrl = 'http://timestamp.digicert.com' }
        Add-Signature $stagedProgram $SigningIdentity $TimestampUrl
    } else {
        Write-Host 'No signing certificate configured: PortaCap.exe is not signed.'
    }
    New-ReleaseZip $zipPath $packageName $stagingPath
} finally {
    Remove-Item -LiteralPath $stagingPath -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host "Built $zipPath"
