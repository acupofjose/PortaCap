<#
.SYNOPSIS
Runs PortaCap for one hardware test step, records the log, and checks it (Windows).

.DESCRIPTION
The Windows counterpart of scripts/hwtest.sh, using the same checker (tools/hwtest/check.py)
and the same log events.

  scripts\hwtest.ps1 list                 list the steps
  scripts\hwtest.ps1 <step>               show instructions, run the app, check the log
  scripts\hwtest.ps1 check <step> [log]   check a log again (default: newest for the step)

Logs and results go to target\hwtest\. Each run uses its own settings file, so a hand-picked
mode or scaling from one step never leaks into the next. Set the HWTEST_FAKE environment
variable (for example to "normal") to try the script itself without hardware. See
docs/HARDWARE_TESTS.md. Needs Python 3.10 or newer. The "tcc" step tests macOS permission
prompts and is not available here.

The exit code is 0 when every rule passed, 1 when a rule failed, 2 when nothing was checked.

.PARAMETER NoPrompt
Start the app without waiting for Enter, for unattended runs (with PORTACAP_SMOKE set the
app also quits by itself).

.EXAMPLE
powershell -ExecutionPolicy Bypass -File scripts\hwtest.ps1 baseline

.EXAMPLE
$env:HWTEST_FAKE = 'normal'; scripts\hwtest.ps1 baseline
#>
[CmdletBinding()]
param(
    [Parameter(Position = 0)][string]$Command = 'list',
    [Parameter(Position = 1)][string]$Step,
    [Parameter(Position = 2)][string]$LogPath,
    [switch]$NoPrompt
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

$repositoryRoot = Split-Path -Parent $PSScriptRoot
$checker = Join-Path $repositoryRoot 'tools\hwtest\check.py'
$outputDirectory = Join-Path $repositoryRoot 'target\hwtest'
$utf8 = New-Object Text.UTF8Encoding -ArgumentList $false

# Ends the script with a message and exit code 2 ("nothing was checked").
function Stop-WithMessage([string]$Message) {
    [Console]::Error.WriteLine($Message)
    exit 2
}

# The first Python 3.10+ among the usual names. "python3" alone is often only the Microsoft
# Store placeholder, so each candidate is tried.
function Find-Python {
    $ErrorActionPreference = 'Continue'
    $probe = 'import sys; sys.exit(0 if sys.version_info >= (3, 10) else 1)'
    foreach ($candidate in @(@('python'), @('py', '-3'), @('python3'))) {
        $name = $candidate[0]
        if (-not (Get-Command $name -CommandType Application -ErrorAction SilentlyContinue)) {
            continue
        }
        $leading = @($candidate | Select-Object -Skip 1)
        & $name @leading -c $probe 2>$null
        if ($LASTEXITCODE -eq 0) { return , $candidate }
    }
    Stop-WithMessage 'Python 3.10 or newer was not found (python, py -3 or python3).'
}

# Runs check.py with UTF-8 both ways, so device names and signs like the multiplication sign
# in mode names arrive intact. Returns its output lines and exit code.
function Invoke-Checker([string[]]$Arguments) {
    $ErrorActionPreference = 'Continue'
    $python = Find-Python
    $leading = @($python | Select-Object -Skip 1)
    $previousEncoding = [Console]::OutputEncoding
    $previousPythonEncoding = $env:PYTHONIOENCODING
    try {
        [Console]::OutputEncoding = $utf8
        $env:PYTHONIOENCODING = 'utf-8'
        $lines = @(& $python[0] @leading $checker @Arguments)
        $exitCode = $LASTEXITCODE
        foreach ($line in $lines) { Write-Host $line }
    } finally {
        $env:PYTHONIOENCODING = $previousPythonEncoding
        [Console]::OutputEncoding = $previousEncoding
    }
    return [pscustomobject]@{ Lines = $lines; ExitCode = $exitCode }
}

function Get-NewestLog([string]$StepName) {
    # The pattern is anchored on the time stamp, so one step never picks up another's log.
    $newest = Get-ChildItem -Path $outputDirectory -Filter "$StepName-*.log" -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -match "^$([regex]::Escape($StepName))-\d{8}-\d{6}\.log$" } |
        Sort-Object Name -Descending |
        Select-Object -First 1
    if ($newest) { return $newest.FullName }
    return $null
}

# Builds the release app and returns the path of portacap.exe.
function Build-App {
    $ErrorActionPreference = 'Continue'
    $targetDirectory = Join-Path $repositoryRoot 'target'
    if ($env:CARGO_TARGET_DIR) { $targetDirectory = $env:CARGO_TARGET_DIR }
    Push-Location $repositoryRoot
    try {
        $targetDirectory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath(
            $targetDirectory)
        & cargo build --release -p portacap-app --target-dir $targetDirectory | Out-Host
        if ($LASTEXITCODE -ne 0) {
            Stop-WithMessage 'The build failed. If it says "access denied", close the running PortaCap first.'
        }
    } finally {
        Pop-Location
    }
    return Join-Path $targetDirectory 'release\portacap.exe'
}

# Runs the app, showing its output and writing it to the log as UTF-8. PowerShell's own
# redirection would re-encode the text and wrap error output, so cmd.exe merges the two
# streams and the bytes are decoded here, once.
function Invoke-AppWithLog([string]$ProgramPath, [string]$Path) {
    $startInfo = New-Object Diagnostics.ProcessStartInfo
    $startInfo.FileName = $env:ComSpec
    $startInfo.Arguments = '/d /s /c ""' + $ProgramPath + '" 2>&1"'
    $startInfo.WorkingDirectory = $repositoryRoot
    $startInfo.UseShellExecute = $false
    $startInfo.RedirectStandardOutput = $true
    $startInfo.StandardOutputEncoding = $utf8
    $writer = New-Object IO.StreamWriter -ArgumentList $Path, $false, $utf8
    $writer.AutoFlush = $true
    $process = $null
    try {
        $process = [Diagnostics.Process]::Start($startInfo)
        while ($null -ne ($line = $process.StandardOutput.ReadLine())) {
            $writer.WriteLine($line)
            Write-Host $line
        }
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) {
            Write-Warning "PortaCap ended with exit code $($process.ExitCode)."
        }
    } finally {
        # Reached early only when the script is interrupted: take the app down with it.
        if ($process -and -not $process.HasExited) {
            & taskkill.exe /T /F /PID $process.Id | Out-Null
        }
        $writer.Dispose()
    }
}

# Sets the variables the app reads for this run, runs it, and puts the old values back, so
# nothing stays behind in the PowerShell window.
function Invoke-TestRun([string]$ProgramPath, [string]$Path, [string]$SettingsPath) {
    $variables = @{
        RUST_LOG              = 'info'
        PORTACAP_LOG_STATS    = '2'
        PORTACAP_SETTINGS_PATH = $SettingsPath
        # Without HWTEST_FAKE this is a hardware run, even if PORTACAP_FAKE is still set.
        PORTACAP_FAKE         = $env:HWTEST_FAKE
        # Plain text in the log, without terminal colour codes.
        NO_COLOR              = '1'
    }
    $previous = @{}
    try {
        foreach ($name in $variables.Keys) {
            $previous[$name] = [Environment]::GetEnvironmentVariable($name)
            [Environment]::SetEnvironmentVariable($name, $variables[$name])
        }
        Invoke-AppWithLog $ProgramPath $Path
    } finally {
        foreach ($name in $previous.Keys) {
            [Environment]::SetEnvironmentVariable($name, $previous[$name])
        }
    }
}

New-Item -ItemType Directory -Force -Path $outputDirectory | Out-Null

if ($Command -eq 'list') {
    exit (Invoke-Checker @('list')).ExitCode
}

if ($Command -eq 'check') {
    if (-not $Step) { Stop-WithMessage 'usage: hwtest.ps1 check <step> [log]' }
    if (-not $LogPath) { $LogPath = Get-NewestLog $Step }
    if (-not $LogPath) { Stop-WithMessage "no log for step $Step yet" }
    if (-not (Test-Path -LiteralPath $LogPath)) { Stop-WithMessage "no log at $LogPath" }
    $resolved = (Resolve-Path -LiteralPath $LogPath).ProviderPath
    exit (Invoke-Checker @('check', $Step, $resolved)).ExitCode
}

$stepName = $Command
if ((Invoke-Checker @('instructions', $stepName)).ExitCode -ne 0) { exit 2 }
Write-Host ''
if (-not $NoPrompt) {
    [void](Read-Host 'Press Enter to start the app (it quits with Ctrl+Q)')
}

$programPath = Build-App
$log = Join-Path $outputDirectory "$stepName-$(Get-Date -Format 'yyyyMMdd-HHmmss').log"
$settingsPath = Join-Path $outputDirectory "settings-$stepName.json"
if (Test-Path -LiteralPath $settingsPath) { Remove-Item -LiteralPath $settingsPath -Force }
Invoke-TestRun $programPath $log $settingsPath

Write-Host ''
Write-Host "Log: $log"
$result = Invoke-Checker @('check', $stepName, $log)
$resultPath = Join-Path $outputDirectory "$stepName.result.txt"
[IO.File]::WriteAllLines($resultPath, [string[]]$result.Lines, $utf8)
Write-Host ''
Write-Host "Tell Claude: `"$stepName is done`" (log: $log)."
exit $result.ExitCode
