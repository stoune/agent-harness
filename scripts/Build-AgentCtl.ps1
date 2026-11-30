[CmdletBinding()]
param(
    [ValidateSet('Auto', 'Native', 'Docker')]
    [string]$Mode = 'Auto',
    [switch]$Clippy,
    [switch]$Test,
    [switch]$Install,
    [string]$InstallDir = ''
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$RepoRoot = Split-Path -Parent $PSScriptRoot
$ManifestPath = Join-Path $RepoRoot 'agent-ctl\Cargo.toml'
$CrateDir = Join-Path $RepoRoot 'agent-ctl'

function Initialize-MsvcDevShell {
    if (Get-Command cl.exe -ErrorAction SilentlyContinue) {
        return
    }
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (-not (Test-Path $vswhere)) {
        return
    }
    $vsPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath | Select-Object -First 1
    if (-not $vsPath) {
        $vsPath = & $vswhere -latest -property installationPath | Select-Object -First 1
    }
    if (-not $vsPath) {
        return
    }
    $devShellDll = Join-Path $vsPath 'Common7\Tools\Microsoft.VisualStudio.DevShell.dll'
    if (Test-Path $devShellDll) {
        Import-Module $devShellDll
        Enter-VsDevShell -VsInstallPath $vsPath -SkipAutomaticLocation -DevCmdArguments '-arch=x64 -host_arch=x64' | Out-Null
    }
}

$hasCargo = $null -ne (Get-Command cargo -ErrorAction SilentlyContinue)
$effectiveMode = switch ($Mode) {
    'Native' { 'Native' }
    'Docker' { 'Docker' }
    'Auto' {
        if ($hasCargo) { 'Native' } else { 'Docker' }
    }
}

$isWinHost = ($env:OS -eq 'Windows_NT')

if ($effectiveMode -eq 'Native') {
    if (-not $hasCargo) {
        throw 'cargo was not found in PATH. Install Rust or pass -Mode Docker.'
    }
    if ($isWinHost) {
        Initialize-MsvcDevShell
    }

    if ($Clippy) {
        & cargo clippy --manifest-path $ManifestPath --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    if ($Test) {
        & cargo test --manifest-path $ManifestPath
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    if ($Install) {
        if ($InstallDir) {
            & cargo install --path $CrateDir --locked --force --root $InstallDir
        } else {
            & cargo install --path $CrateDir --locked --force
        }
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    } elseif (-not $Clippy -and -not $Test) {
        & cargo build --manifest-path $ManifestPath --release
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }
} else {
    if (-not (Get-Command docker -ErrorAction SilentlyContinue)) {
        throw 'Neither cargo nor docker was found in PATH.'
    }
    $targetTriple = if ($isWinHost) {
        'x86_64-pc-windows-gnu'
    } else {
        'x86_64-unknown-linux-musl'
    }
    $outDir = if ($InstallDir) {
        $InstallDir
    } else {
        Join-Path $HOME '.cargo\bin'
    }
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null
    $dockerfile = Join-Path $RepoRoot 'docker\Dockerfile.agent-ctl'

    & docker build --file $dockerfile --build-arg "TARGET=$targetTriple" --target artifact --output "type=local,dest=$outDir" $RepoRoot
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    Write-Host "Installed standalone native agent-ctl binary into $outDir via one-shot Docker build."
}
