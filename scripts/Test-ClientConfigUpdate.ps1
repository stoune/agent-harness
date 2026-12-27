$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$root = Join-Path ([IO.Path]::GetTempPath()) ("harness-client-update-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
$source = Join-Path $root 'template'
$emptyHooks = Join-Path $root 'empty-hooks'
$environment = @{
    GIT_AUTHOR_NAME = 'Harness E2E'
    GIT_AUTHOR_EMAIL = 'harness-e2e@example.invalid'
    GIT_COMMITTER_NAME = 'Harness E2E'
    GIT_COMMITTER_EMAIL = 'harness-e2e@example.invalid'
    GIT_CONFIG_COUNT = '2'
    GIT_CONFIG_KEY_0 = 'core.longpaths'
    GIT_CONFIG_VALUE_0 = 'true'
    GIT_CONFIG_KEY_1 = 'core.autocrlf'
    GIT_CONFIG_VALUE_1 = 'false'
}
$previousEnvironment = @{}

function Invoke-FixtureGit([string]$Path, [string[]]$Arguments) {
    & git -C $Path -c "core.hooksPath=$emptyHooks" @Arguments
    if ($LASTEXITCODE -ne 0) { throw "Git failed in fixture: $($Arguments -join ' ')" }
}

try {
    foreach ($name in $environment.Keys) {
        $previousEnvironment[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
        [Environment]::SetEnvironmentVariable($name, $environment[$name], 'Process')
    }
    New-Item -ItemType Directory -Path $source, $emptyHooks -Force | Out-Null
    Copy-Item (Join-Path $repoRoot 'copier.yml') $source
    Copy-Item (Join-Path $repoRoot 'template') $source -Recurse
    Invoke-FixtureGit $source @('init', '-q', '-b', 'main')
    Invoke-FixtureGit $source @('add', '.')
    # privacy-scan: ignore-start -- Fixture Git arguments, not an author email
    Invoke-FixtureGit $source @('commit', '-q', '-m', 'fixture v1')
    # privacy-scan: ignore-end
    Invoke-FixtureGit $source @('tag', 'v1.0.0')

    $profiles = @(
        @{ Name = 'github'; Config = '.github\hooks\guardrails.json'; Old = '"timeoutSec": 5'; New = '"timeoutSec": 7'; Extra = '.github\copilot-instructions.md' },
        @{ Name = 'codex'; Config = '.codex\hooks.json'; Old = 'startup|resume|compact'; New = 'startup|resume'; Extra = '.codex\config.toml' },
        @{ Name = 'opencode'; Config = '.opencode\opencode.json'; Old = '".github/instructions/*.instructions.md"'; New = '".github/instructions/*.instructions.md", "local-instructions.md"'; Extra = 'opencode.json' }
    )
    foreach ($profile in $profiles) {
        $dest = Join-Path $root $profile.Name
        New-Item -ItemType Directory -Path $dest -Force | Out-Null
        & copier copy --trust --defaults -d "project_name=p0-$($profile.Name)" -d "agent_targets=$($profile.Name)" $source $dest
        if ($LASTEXITCODE -ne 0) { throw "Copier copy failed for $($profile.Name)" }
        Invoke-FixtureGit $dest @('init', '-q', '-b', 'main')
        $configPath = Join-Path $dest $profile.Config
        $content = [IO.File]::ReadAllText($configPath)
        if (-not $content.Contains($profile.Old)) { throw "Missing expected config field for $($profile.Name)" }
        [IO.File]::WriteAllText($configPath, $content.Replace($profile.Old, $profile.New), [Text.UTF8Encoding]::new($false))
        $extra = switch ($profile.Name) {
            'github' { "# Local Copilot instructions`n" }
            'codex' { "model = `"local-model`"`n" }
            'opencode' { "{`"instructions`":[`"local-instructions.md`"]}`n" }
        }
        [IO.File]::WriteAllText((Join-Path $dest $profile.Extra), $extra, [Text.UTF8Encoding]::new($false))
        Invoke-FixtureGit $dest @('add', '.')
        # privacy-scan: ignore-start -- Fixture Git arguments, not an author email
        Invoke-FixtureGit $dest @('commit', '-q', '-m', 'local configuration')
        # privacy-scan: ignore-end
    }

    $agentsTemplate = Join-Path $source 'template\AGENTS.md.jinja'
    [IO.File]::AppendAllText($agentsTemplate, "`nP0 fixture upstream update.`n")
    Invoke-FixtureGit $source @('add', '.')
    # privacy-scan: ignore-start -- Fixture Git arguments, not an author email
    Invoke-FixtureGit $source @('commit', '-q', '-m', 'fixture v2')
    # privacy-scan: ignore-end
    Invoke-FixtureGit $source @('tag', 'v2.0.0')

    foreach ($profile in $profiles) {
        $dest = Join-Path $root $profile.Name
        $configPath = Join-Path $dest $profile.Config
        $before = [IO.File]::ReadAllText($configPath)
        $extraPath = Join-Path $dest $profile.Extra
        $extraBefore = [IO.File]::ReadAllText($extraPath)
        Push-Location $dest
        try {
            & copier update --trust --defaults
            if ($LASTEXITCODE -ne 0) { throw "Copier update failed for $($profile.Name)" }
        } finally { Pop-Location }
        if ([IO.File]::ReadAllText($configPath) -cne $before) { throw "Local generated config changed for $($profile.Name)" }
        if ([IO.File]::ReadAllText($extraPath) -cne $extraBefore) { throw "Local separate config changed for $($profile.Name)" }
        if (-not [IO.File]::ReadAllText((Join-Path $dest 'AGENTS.md')).Contains('P0 fixture upstream update.')) {
            throw "Upstream update missing for $($profile.Name)"
        }
        Write-Output "PASS: $($profile.Name) preserves modified generated config and user-created files on an unrelated upstream update; no client was run"
    }
} finally {
    foreach ($name in $previousEnvironment.Keys) {
        [Environment]::SetEnvironmentVariable($name, $previousEnvironment[$name], 'Process')
    }
    if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root -Recurse -Force }
}
