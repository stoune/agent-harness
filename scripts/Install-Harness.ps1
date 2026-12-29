[CmdletBinding()]
param(
    [ValidateSet('Auto', 'Native', 'Docker')]
    [string]$BuildMode = 'Auto',
    [switch]$SkipAgentCtlBuild,
    [switch]$EnsureCopier,
    [string[]]$Skills = @('bootstrap-harness', 'task', 'stitch-mockup-to-prd', 'prd-to-rfc', 'board', 'qwen-svg')
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$RepoRoot = Split-Path -Parent $PSScriptRoot
$SkillsRootSrc = Join-Path $RepoRoot 'skills'

if (-not $SkipAgentCtlBuild) {
    $buildScript = Join-Path $PSScriptRoot 'Build-AgentCtl.ps1'
    & $buildScript -Mode $BuildMode -Install
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

if ($EnsureCopier -and -not (Get-Command copier -ErrorAction SilentlyContinue)) {
    if (Get-Command uv -ErrorAction SilentlyContinue) {
        & uv tool install copier
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    } else {
        Write-Warning 'copier is not in PATH and uv was not found. Use scripts/Invoke-Copier.ps1 (Docker fallback) or install copier.'
    }
}

$AgentsRoot = Join-Path $HOME '.agents'
New-Item -ItemType Directory -Force -Path (Join-Path $AgentsRoot 'skills') | Out-Null
$CopilotRoot = Join-Path $HOME '.copilot'
$ClaudeRoot = Join-Path $HOME '.claude'

foreach ($skillName in $Skills) {
    $skillSrc = Join-Path $SkillsRootSrc "$skillName\SKILL.md"
    if (-not (Test-Path $skillSrc)) {
        throw "Skill '$skillName' not found at $skillSrc"
    }
    $dstDir = Join-Path $AgentsRoot "skills\$skillName"
    New-Item -ItemType Directory -Force -Path $dstDir | Out-Null
    $dstFile = Join-Path $dstDir 'SKILL.md'
    Copy-Item -Force -Path $skillSrc -Destination $dstFile
    Write-Host "Installed global skill /$skillName -> $dstFile"

    if (Test-Path $CopilotRoot) {
        $copilotSkillDir = Join-Path $CopilotRoot "skills\$skillName"
        New-Item -ItemType Directory -Force -Path $copilotSkillDir | Out-Null
        Copy-Item -Force -Path $skillSrc -Destination (Join-Path $copilotSkillDir 'SKILL.md')
    }

    if (Test-Path $ClaudeRoot) {
        $claudeSkillDir = Join-Path $ClaudeRoot "skills\$skillName"
        New-Item -ItemType Directory -Force -Path $claudeSkillDir | Out-Null
        Copy-Item -Force -Path $skillSrc -Destination (Join-Path $claudeSkillDir 'SKILL.md')
    }
}

$SourceRecord = Join-Path $AgentsRoot 'harness-source.txt'
[System.IO.File]::WriteAllText($SourceRecord, "$RepoRoot`n", [System.Text.UTF8Encoding]::new($false))
Write-Host "Recorded local template source -> $SourceRecord"
