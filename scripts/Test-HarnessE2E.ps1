[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$RepoRoot = Split-Path -Parent $PSScriptRoot
# Copier compares paths with Git's resolved root, so leave a junction or symlink path first.
$ResolvedRoot = & git -C $RepoRoot rev-parse --show-toplevel
if ($LASTEXITCODE -ne 0) { throw "Not a Git worktree: $RepoRoot" }
$RepoRoot = [System.IO.Path]::GetFullPath($ResolvedRoot)
$AgentCtlReleaseDir = Join-Path $RepoRoot 'agent-ctl\target\release'
$ExpectedAgentCtl = Join-Path $AgentCtlReleaseDir 'agent-ctl.exe'
if (-not (Test-Path -LiteralPath $ExpectedAgentCtl -PathType Leaf)) {
    throw 'Build the worktree release binary with .\scripts\Build-AgentCtl.ps1 -Mode Native before running this E2E suite.'
}
$env:PATH = "$AgentCtlReleaseDir;$env:PATH"
$ResolvedAgentCtl = (Get-Command agent-ctl -ErrorAction Stop).Source
if ([System.IO.Path]::GetFullPath($ResolvedAgentCtl) -ine [System.IO.Path]::GetFullPath($ExpectedAgentCtl)) {
    throw "E2E resolved agent-ctl outside the worktree release directory: $ResolvedAgentCtl"
}
$TempRoot = Join-Path $RepoRoot ('.agent-harness-e2e-' + [Guid]::NewGuid().ToString('N'))

function Assert-True([bool]$Condition, [string]$Message) {
    if (-not $Condition) {
        throw "ASSERTION FAILED: $Message"
    }
}


function Invoke-AgentCtlJson([string]$WorkDir, [string[]]$Arguments, [AllowNull()][string]$InputJson = $null) {
    Push-Location $WorkDir
    try {
        if ($null -eq $InputJson) {
            $output = & agent-ctl @Arguments 2>&1
        } else {
            $output = $InputJson | & agent-ctl @Arguments 2>&1
        }
        $exitCode = $LASTEXITCODE
        Assert-True ($exitCode -eq 0) "agent-ctl $($Arguments -join ' ') failed in $WorkDir ($exitCode)"
        $json = $output -join [Environment]::NewLine
        try {
            return ConvertFrom-Json -InputObject $json
        } catch {
            throw ("agent-ctl returned invalid JSON in {0}: {1}" -f $WorkDir, $json)
        }
    } finally {
        Pop-Location
    }
}

function Assert-OpenCodePermissions($Config, [string]$Scenario, [bool]$Iac) {
    $rules = $Config.permission.bash
    foreach ($pattern in @('*git push*', '*git -* push*', '*git fetch*', '*git reset*--hard*', '*gh pr create*', '*gh release create*', '*copier update*')) {
        Assert-True ($rules.$pattern -ceq 'ask') "$Scenario OpenCode config must ask for $pattern"
    }
    foreach ($pattern in @('*taskkill*/IM*', '*Stop-Process*-Name*', 'pkill*', 'killall*')) {
        Assert-True ($rules.$pattern -ceq 'deny') "$Scenario OpenCode config must deny $pattern"
    }
    foreach ($pattern in @('*terraform destroy*', '*tofu destroy*')) {
        $present = $null -ne $rules.PSObject.Properties[$pattern]
        Assert-True ($present -eq $Iac) "$Scenario OpenCode config has the wrong IaC rule state for $pattern"
        if ($Iac) { Assert-True ($rules.$pattern -ceq 'deny') "$Scenario OpenCode config must deny $pattern" }
    }
    Assert-True ($null -eq $rules.PSObject.Properties['*']) "$Scenario OpenCode config must not override the user's default shell permission"
}

function Assert-CodexDenied($Output, [string]$Scenario) {
    Assert-True ($Output.hookSpecificOutput.hookEventName -ceq 'PreToolUse') "$Scenario used the wrong Codex event envelope"
    Assert-True ($Output.hookSpecificOutput.permissionDecision -ceq 'deny') "$Scenario was not denied by the Codex hook"
}

function Assert-EquivalentFiles([string]$CanonicalRoot, [string]$MirrorRoot, [string]$Scenario) {
    Assert-True (Test-Path -LiteralPath $CanonicalRoot -PathType Container) "$Scenario is missing canonical skills"
    Assert-True (Test-Path -LiteralPath $MirrorRoot -PathType Container) "$Scenario is missing mirrored skills"
    $canonicalFiles = @(Get-ChildItem -LiteralPath $CanonicalRoot -Recurse -File | ForEach-Object { $_.FullName.Substring($CanonicalRoot.Length + 1) } | Sort-Object)
    $mirrorFiles = @(Get-ChildItem -LiteralPath $MirrorRoot -Recurse -File | ForEach-Object { $_.FullName.Substring($MirrorRoot.Length + 1) } | Sort-Object)
    Assert-True (($canonicalFiles -join [Environment]::NewLine) -ceq ($mirrorFiles -join [Environment]::NewLine)) "$Scenario skill file lists differ"
    foreach ($relative in $canonicalFiles) {
        $canonicalHash = (Get-FileHash -LiteralPath (Join-Path $CanonicalRoot $relative) -Algorithm SHA256).Hash
        $mirrorHash = (Get-FileHash -LiteralPath (Join-Path $MirrorRoot $relative) -Algorithm SHA256).Hash
        Assert-True ($canonicalHash -eq $mirrorHash) "$Scenario skill contents differ at $relative"
    }
}

function Invoke-CheckedGit([string]$WorkDir, [string[]]$GitArgs) {
    Push-Location $WorkDir
    try {
        & git @GitArgs
        if ($LASTEXITCODE -ne 0) {
            throw "git $($GitArgs -join ' ') failed in $WorkDir ($LASTEXITCODE)"
        }
    } finally {
        Pop-Location
    }
}

function Assert-BlockedPush([string]$WorkDir, [string]$RefSpec, [string]$Scenario) {
    $previousErrorActionPreference = $ErrorActionPreference
    try {
        $ErrorActionPreference = 'Continue'
        $output = & git -C $WorkDir push push-test $RefSpec 2>&1
        $exitCode = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $previousErrorActionPreference
    }
    Assert-True ($exitCode -ne 0) "pre-push hook allowed $Scenario"
    Assert-True (($output -join "`n").Contains('Blocked push to')) "pre-push hook did not explain the rejection for $Scenario"
}

# Isolate fixtures from the user's line-ending settings. Copier copies plain files with
# checkout line endings but renders templates with LF.
$GitEnvironment = @{ GIT_CONFIG_COUNT = '1'; GIT_CONFIG_KEY_0 = 'core.autocrlf'; GIT_CONFIG_VALUE_0 = 'false' }
$PreviousGitEnvironment = @{}
foreach ($name in $GitEnvironment.Keys) {
    $PreviousGitEnvironment[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
    [Environment]::SetEnvironmentVariable($name, $GitEnvironment[$name], 'Process')
}

try {
    New-Item -ItemType Directory -Force -Path $TempRoot | Out-Null
    $TemplateRepo = Join-Path $TempRoot 'template-src'
    $ProfileADir  = Join-Path $TempRoot 'kotlin-android-ui'
    $ProfileBDir  = Join-Path $TempRoot 'rust-iac'
    $ProfileOpenCodeDir = Join-Path $TempRoot 'opencode-only'
    $CodexOnlyDir = Join-Path $TempRoot 'codex-only'
    $ProfileLiteNoDecisionDir = Join-Path $TempRoot 'lite-no-decision-log'
    $ProfileLiteNoStarterDir = Join-Path $TempRoot 'lite-no-starter-rows'

    # 1. Stage a clean git-tagged copy of the template so `copier update` can resolve VCS tags.
    New-Item -ItemType Directory -Force -Path $TemplateRepo | Out-Null
    Copy-Item -Path (Join-Path $RepoRoot 'copier.yml') -Destination $TemplateRepo
    Copy-Item -Recurse -Path (Join-Path $RepoRoot 'template') -Destination (Join-Path $TemplateRepo 'template')

    Invoke-CheckedGit $TemplateRepo @('init', '-b', 'main')
    Invoke-CheckedGit $TemplateRepo @('config', 'core.longpaths', 'true')
    Invoke-CheckedGit $TemplateRepo @('config', 'user.name', 'E2E Runner')
    Invoke-CheckedGit $TemplateRepo @('config', 'user.email', 'e2e@example.invalid')
    Invoke-CheckedGit $TemplateRepo @('add', '.')
    Invoke-CheckedGit $TemplateRepo ('commit', '-q', '-m', 'chore: initial template v0.1.0')
    Invoke-CheckedGit $TemplateRepo @('tag', 'v0.1.0')

    # 2. Profile A: Pure Kotlin Android + UI (NO Python, NO Rust, NO IaC, NO TS).
    Write-Host '==> Testing Profile A: Kotlin Android + UI (zero Python/Rust)...'
    New-Item -ItemType Directory -Force -Path $ProfileADir | Out-Null
    Invoke-CheckedGit $ProfileADir @('init', '-b', 'feat/mobile-bootstrap')
    Invoke-CheckedGit $ProfileADir @('config', 'user.name', 'E2E Runner')
    Invoke-CheckedGit $ProfileADir @('config', 'user.email', 'e2e@example.invalid')

    & copier copy --trust --defaults `
        -d project_name=mobile-wallet `
        -d project_summary="Android Compose mobile client." `
        -d agent_targets=all `
        -d workflow_mode=standard `
        -d chat_language=uk `
        -d docs_language=uk `
        -d use_sharded_roadmap=true `
        -d include_copilot_coauthor=true `
        -d include_agent_coauthors=true `
        -d stack_kotlin=android `
        -d kotlin_base_package=com.acme.wallet `
        -d stack_rust=false `
        -d stack_python=false `
        -d stack_iac=false `
        -d stack_ts=false `
        -d has_ui=true `
        $TemplateRepo $ProfileADir
    if ($LASTEXITCODE -ne 0) { throw 'copier copy failed for Profile A' }

    # Verify expected Kotlin + UI + Structural STE-UA + Core files exist.
    $expectedA = @(
        '.copier-answers.yml',
        'AGENTS.md',
        '.opencode\opencode.json',
        'CLAUDE.md',
        '.claude\settings.json',
        '.agent\rules\harness.md',
        '.github\harness.toml',
        '.github\hooks\guardrails.json',
        '.githooks\commit-msg',
        '.github\instructions\documentation.instructions.md',
        '.github\instructions\kotlin.instructions.md',
        '.github\skills\verify-kotlin\SKILL.md',
        '.github\skills\prd-to-rfc\SKILL.md',
        '.github\skills\stitch-mockup-to-prd\SKILL.md',
        'config\konsist\ArchitectureKonsistTest.kt',
        'docs\ui-bench\onion-skin-template.html',
        'scripts\New-UiAcceptanceBench.ps1',
        'scripts\Invoke-FastGates.ps1',
        'docs\roadmap.md',
        'docs\tasks\T-001.md',
        'docs\QUICKSTART-AGENT.md'
    )
    foreach ($rel in $expectedA) {
        Assert-True (Test-Path (Join-Path $ProfileADir $rel)) "Profile A missing expected file: $rel"
    }
    Assert-True (-not (Test-Path (Join-Path $ProfileADir '.github\skills\learn-init'))) 'Profile A standard mode must not generate learning skills'
    Assert-True (-not (Test-Path (Join-Path $ProfileADir 'docs\learning'))) 'Profile A standard mode must not generate learning curricula'
    Assert-True (-not (Test-Path (Join-Path $ProfileADir 'docs\decisions.md'))) 'Profile A standard mode must not generate a decision journal'
    Assert-True (-not (Test-Path (Join-Path $ProfileADir '.github\decision-sequence.toml'))) 'Profile A standard mode must not generate a decision sequence'
    $standardAgents = Get-Content -Raw (Join-Path $ProfileADir 'AGENTS.md')
    Assert-True ($standardAgents.Contains('agent-ctl privacy --help')) 'Profile A missing privacy exception guidance'
    $documentationA = Get-Content -Raw (Join-Path $ProfileADir '.github\instructions\documentation.instructions.md')
    Assert-True ($standardAgents.Contains('Explain unfamiliar terms and acronyms on first use')) 'Profile A missing chat readability guidance'
    Assert-True ($documentationA.Contains('Explain unfamiliar terms and acronyms on first use')) 'Profile A missing documentation readability guidance'
    Assert-True ($documentationA.Contains('Structural STE-UA')) 'Profile A missing Ukrainian structural guidance'
    Assert-True ($standardAgents.Contains('Planning Workflow (`standard` Mode)')) 'Profile A standard workflow changed unexpectedly'
    Assert-True ($standardAgents.Contains('include_copilot_coauthor')) 'Profile A should document the co-author setting'
    Assert-True ($standardAgents.Contains('include_agent_coauthors')) 'Profile A should document the agent co-author setting'
    Assert-True ($standardAgents.Contains('Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>')) 'Profile A should specify the exact co-author trailer'
    Assert-True ($standardAgents.Contains('If a setting is `false`, `.githooks/commit-msg` removes the matching agent trailers')) 'Profile A should document commit-msg enforcement when disabled'
    Assert-True ($standardAgents.Contains('Use worktree-relative shell paths')) 'Generated instructions omit worktree-relative command paths'
    Assert-True ($standardAgents.Contains('Do not bypass hooks or approvals')) 'Generated instructions omit integration permission boundaries'
    Assert-True ($standardAgents.Contains('Rebase only the feature branch onto the target branch')) 'Generated instructions omit feature rebasing'
    Assert-True ($standardAgents.Contains('Run the task checks and repository verification gates on the rebased feature branch')) 'Generated instructions omit post-rebase checks'
    Assert-True ($standardAgents.Contains('git merge --ff-only <feature-branch>')) 'Generated instructions omit fast-forward-only merging'
    Assert-True ($standardAgents.Contains('verify that the feature branch is an ancestor of the target branch')) 'Generated instructions omit integration verification'
    Assert-True ($standardAgents.Contains('leave the worktree and branch intact')) 'Generated instructions omit active worktree protection'
    Assert-True ($standardAgents.Contains('git branch -d <feature-branch>')) 'Generated instructions omit safe branch cleanup'
    $rebaseIndex = $standardAgents.IndexOf('Rebase only the feature branch onto the target branch')
    $checksIndex = $standardAgents.IndexOf('Run the task checks and repository verification gates on the rebased feature branch')
    $mergeIndex = $standardAgents.IndexOf('git merge --ff-only <feature-branch>')
    $verifyIndex = $standardAgents.IndexOf('verify that the feature branch is an ancestor of the target branch')
    $cleanupIndex = $standardAgents.IndexOf('git branch -d <feature-branch>')
    Assert-True ($rebaseIndex -lt $checksIndex -and $checksIndex -lt $mergeIndex -and $mergeIndex -lt $verifyIndex -and $verifyIndex -lt $cleanupIndex) 'Generated integration steps are out of order'
    $profileAHarness = Get-Content -Raw (Join-Path $ProfileADir '.github\harness.toml')
    Assert-True ($profileAHarness.Contains('include_copilot_coauthor = true')) 'Profile A should render the enabled co-author setting'
    Assert-True ($profileAHarness.Contains('include_agent_coauthors = true')) 'Profile A should render the enabled agent co-author setting'
    Assert-True ($standardAgents.Contains('Never change paths to bypass an approval or access restriction')) 'Generated instructions omit permission boundaries'
    Assert-True (-not $standardAgents.Contains('Learning Workflow')) 'Profile A standard workflow contains tutor instructions'
    Assert-True ((Get-Content -Raw (Join-Path $ProfileADir 'CLAUDE.md')).Trim() -eq '@AGENTS.md') 'CLAUDE.md must import AGENTS.md'
    $claudeSettings = Get-Content -Raw (Join-Path $ProfileADir '.claude\settings.json') | ConvertFrom-Json
    Assert-True ($claudeSettings.hooks.PreToolUse[0].hooks[0].command.Contains('agent-ctl hook pre-tool-use')) 'Claude settings must invoke the native pre-tool-use guardrail'
    Assert-True ($claudeSettings.hooks.SessionStart[0].hooks[0].command.Contains('agent-ctl hook session-start --host claude')) 'Claude settings must inject startup context'
    Assert-EquivalentFiles (Join-Path $ProfileADir '.github\skills') (Join-Path $ProfileADir '.claude\skills') 'Profile A Claude'
    Assert-True ($standardAgents.Contains('Let the pre-commit hook run the staged privacy scan')) 'Generated instructions must leave staged scans to the hook'
    $antigravityRule = Get-Content -Raw (Join-Path $ProfileADir '.agent\rules\harness.md')
    Assert-True ($antigravityRule.Contains('trigger: always_on')) 'Antigravity rule must declare its always_on trigger'
    $openCodeConfig = Get-Content -Raw (Join-Path $ProfileADir '.opencode\opencode.json') | ConvertFrom-Json
    Assert-True ($openCodeConfig.skills -contains './.github/skills') 'OpenCode config must expose generated skills'
    Assert-True ($openCodeConfig.instructions -contains '.github/instructions/*.instructions.md') 'OpenCode config must expose scoped instructions'
    Assert-OpenCodePermissions $openCodeConfig 'Profile A' $false


    # Generate a dedicated Codex-only fixture alongside the all-target profile.
    New-Item -ItemType Directory -Force -Path $CodexOnlyDir | Out-Null
    Invoke-CheckedGit $CodexOnlyDir @('init', '-b', 'main')
    Invoke-CheckedGit $CodexOnlyDir @('config', 'user.name', 'E2E Runner')
    Invoke-CheckedGit $CodexOnlyDir @('config', 'user.email', 'e2e@example.invalid')
    Invoke-CheckedGit $CodexOnlyDir @('config', 'core.hooksPath', (Join-Path $TempRoot 'no-hooks'))
    Push-Location $CodexOnlyDir
    try {
        $copyArgs = @('copy', '--trust', '--defaults', '-d', 'project_name=codex-only', '-d', 'agent_targets=codex', $TemplateRepo, '.')
        & copier @copyArgs
        if ($LASTEXITCODE -ne 0) { throw 'copier copy failed for Codex-only profile' }
    } finally {
        Pop-Location
    }

    # Verify Codex generation for all targets and for the Codex-only target.
    foreach ($codexProfile in @(@{ Name = 'Profile A'; Root = $ProfileADir }, @{ Name = 'Codex-only'; Root = $CodexOnlyDir })) {
        $codexHooksPath = Join-Path $codexProfile.Root '.codex\hooks.json'
        Assert-True (Test-Path -LiteralPath $codexHooksPath -PathType Leaf) "$($codexProfile.Name) is missing .codex/hooks.json"
        $codexHooks = Get-Content -Raw -LiteralPath $codexHooksPath | ConvertFrom-Json
        $rootKeys = @($codexHooks.PSObject.Properties.Name)
        Assert-True (($rootKeys -join ',') -ceq 'hooks') "$($codexProfile.Name) Codex config must use the hooks root schema"
        $eventKeys = @($codexHooks.hooks.PSObject.Properties.Name)
        Assert-True ($eventKeys -ccontains 'SessionStart') "$($codexProfile.Name) Codex hooks must use SessionStart"
        Assert-True ($eventKeys -ccontains 'PreToolUse') "$($codexProfile.Name) Codex hooks must use PreToolUse"
        $sessionHook = $codexHooks.hooks.SessionStart | Select-Object -First 1
        Assert-True ($sessionHook.matcher.Contains('startup')) "$($codexProfile.Name) SessionStart matcher omitted startup"
        Assert-True ($sessionHook.hooks[0].type -eq 'command') "$($codexProfile.Name) SessionStart hook must be a command"
        Assert-True ($sessionHook.hooks[0].command -ceq 'agent-ctl hook session-start --host codex') "$($codexProfile.Name) SessionStart command omitted explicit Codex host"
        $preToolHook = $codexHooks.hooks.PreToolUse | Where-Object { $_.matcher -cmatch '(^|\|)Bash(\||$)' } | Select-Object -First 1
        Assert-True ($null -ne $preToolHook) "$($codexProfile.Name) PreToolUse matcher omitted Bash"
        Assert-True ($preToolHook.hooks[0].type -eq 'command') "$($codexProfile.Name) PreToolUse hook must be a command"
        Assert-True ($preToolHook.hooks[0].command -ceq 'agent-ctl hook pre-tool-use --host codex') "$($codexProfile.Name) PreToolUse command omitted explicit Codex host"
        $configPaths = @($codexHooksPath, (Join-Path $codexProfile.Root '.github\harness.toml'))
        foreach ($configPath in $configPaths) {
            $configText = [System.IO.File]::ReadAllText($configPath)
            Assert-True (-not [regex]::IsMatch($configText, '(?i)\b(model|provider)\b')) "$($codexProfile.Name) template config leaked model/provider fields"
        }
        Assert-EquivalentFiles (Join-Path $codexProfile.Root '.github\skills') (Join-Path $codexProfile.Root '.agents\skills') "$($codexProfile.Name)"
        $codexRules = Get-Content -Raw -LiteralPath (Join-Path $codexProfile.Root '.codex\rules\agent-ctl.rules')
        Assert-True ($codexRules.Contains('pattern = ["agent-ctl", "plan", ["claim", "release", "progress"]]')) "$($codexProfile.Name) Codex rules must allow the claim commands"
        Assert-True ($codexRules.Contains('pattern = ["agent-ctl", "board", "serve"]')) "$($codexProfile.Name) Codex rules must allow the local board"
        Assert-True ([regex]::Matches($codexRules, 'prefix_rule\(').Count -eq 2) "$($codexProfile.Name) Codex rules must contain two rules"
        $ownRules = Get-Content -Raw -LiteralPath (Join-Path $RepoRoot '.codex\rules\agent-ctl.rules')
        Assert-True ($codexRules -ceq $ownRules) "$($codexProfile.Name) Codex rules differ from this repository's rules"
    }

    # Exercise the rendered Codex contract through the locally built CLI.
    $codexHarnessPath = Join-Path $CodexOnlyDir '.github\harness.toml'
    $codexHarness = [System.IO.File]::ReadAllText($codexHarnessPath)
    $approvalSetting = '[guardrails]' + [Environment]::NewLine + 'interactive_approval = true'
    $approvalEnabledHarness = $codexHarness.Replace('[guardrails]', $approvalSetting)
    Assert-True ($approvalEnabledHarness -ne $codexHarness) 'Codex-only approval fixture could not find [guardrails]'
    [System.IO.File]::WriteAllText($codexHarnessPath, $approvalEnabledHarness, [System.Text.UTF8Encoding]::new($false))

    $codexPreToolArgs = @('hook', 'pre-tool-use', '--host', 'codex')
    $malformedCodexPayloads = @(
        'not json',
        '[]',
        '{}',
        '{"tool_name":"Bash"}',
        '{"tool_name":"Bash","tool_input":{"command":42}}',
        '{"tool_name":"Bash","tool_input":{"command":"git status","cmd":"git push origin main"}}'
    )
    foreach ($payload in $malformedCodexPayloads) {
        $decision = Invoke-AgentCtlJson -WorkDir $CodexOnlyDir -Arguments $codexPreToolArgs -InputJson $payload
        Assert-CodexDenied $decision 'Malformed Codex payload'
    }

    foreach ($toolName in @('Bash', 'exec_command', 'functions.exec_command', 'powershell', 'pwsh', 'sh', 'cmd', 'terminal', 'shell', 'run_in_terminal')) {
        foreach ($commandKey in @('command', 'cmd')) {
            $toolInput = @{}
            $toolInput[$commandKey] = 'git push origin main'
            $payload = @{ tool_name = $toolName; tool_input = $toolInput } | ConvertTo-Json -Compress -Depth 4
            $decision = Invoke-AgentCtlJson -WorkDir $CodexOnlyDir -Arguments $codexPreToolArgs -InputJson $payload
            Assert-CodexDenied $decision "Codex shell alias $toolName/$commandKey"
        }
    }

    $codexAsk = Invoke-AgentCtlJson -WorkDir $CodexOnlyDir -Arguments $codexPreToolArgs -InputJson '{"tool_name":"Bash","tool_input":{"command":"copier update --trust --defaults"}}'
    Assert-CodexDenied $codexAsk 'Codex ask policy'
    Assert-True ($codexAsk.hookSpecificOutput.permissionDecisionReason.Contains('does not support ask')) 'Codex approval request did not explain the deny mapping'
    $copilotAsk = Invoke-AgentCtlJson -WorkDir $CodexOnlyDir -Arguments @('hook', 'pre-tool-use', '--host', 'copilot') -InputJson '{"toolName":"bash","toolArgs":{"command":"copier update --trust --defaults"}}'
    Assert-True ($copilotAsk.permissionDecision -ceq 'ask') 'Copilot approval request did not remain ask'
    Assert-True ($null -eq $copilotAsk.PSObject.Properties['hookSpecificOutput']) 'Copilot approval request unexpectedly used the nested Codex envelope'

    # Verify nested cwd resolution from a linked worktree before checking SessionStart output.
    Invoke-CheckedGit $CodexOnlyDir @('add', '.')
    Invoke-CheckedGit $CodexOnlyDir ('commit', '-q', '-m', 'chore: create Codex fixture')
    $CodexWorktreeDir = Join-Path $TempRoot 'codex-only-linked'
    Invoke-CheckedGit $CodexOnlyDir @('worktree', 'add', '-b', 'e2e/codex-linked', $CodexWorktreeDir, 'HEAD')
    $CodexNestedDir = Join-Path $CodexWorktreeDir 'src\nested'
    New-Item -ItemType Directory -Force -Path $CodexNestedDir | Out-Null
    $codexSession = Invoke-AgentCtlJson -WorkDir $CodexNestedDir -Arguments @('hook', 'session-start', '--host', 'codex')
    Assert-True ($codexSession.hookSpecificOutput.hookEventName -ceq 'SessionStart') 'Codex SessionStart used the wrong event envelope'
    $sessionContext = $codexSession.hookSpecificOutput.additionalContext
    Assert-True ($sessionContext.Contains('[codex-only session-start]')) 'nested cwd lost the project config at the worktree root'
    Assert-True ($sessionContext.Contains('branch=e2e/codex-linked | linked_worktree=true')) 'nested cwd did not resolve the linked worktree root'

    # Verify strict absence of Python/Rust/IaC/TS artifacts and tool names.
    $forbiddenFilesA = @(
        'tach.toml',
        'deny.toml',
        '.dependency-cruiser.cjs',
        '.github\instructions\python.instructions.md',
        '.github\instructions\rust.instructions.md',
        '.github\instructions\iac.instructions.md',
        '.github\instructions\typescript.instructions.md',
        '.github\skills\verify-python',
        '.github\skills\verify-rust',
        '.github\skills\verify-iac',
        '.github\skills\verify-ts'
    )
    foreach ($rel in $forbiddenFilesA) {
        Assert-True (-not (Test-Path (Join-Path $ProfileADir $rel))) "Profile A contains unexpected cross-stack path: $rel"
    }
    $pyOrRs = Get-ChildItem -Path $ProfileADir -Recurse -Include '*.py', '*.rs' -File -ErrorAction SilentlyContinue
    Assert-True ($null -eq $pyOrRs) 'Profile A must not contain any .py or .rs files'

    $forbiddenTermsA = @('pyproject.toml', 'ruff', 'mypy', 'ty check', 'python_type_checker', '.venv', 'tach', 'Cargo.toml', 'cargo ', 'clippy', 'deny.toml', 'terraform', 'biome')
    foreach ($checkRel in ('AGENTS.md', 'scripts\Invoke-FastGates.ps1', 'scripts\fast-gates.sh', '.githooks\commit-msg', '.githooks\pre-commit', '.githooks\pre-push', '.ignore', '.editorconfig', '.copier-answers.yml')) {
        $txt = Get-Content -Raw -Path (Join-Path $ProfileADir $checkRel)
        foreach ($term in $forbiddenTermsA) {
            Assert-True (-not $txt.Contains($term)) "Profile A file '$checkRel' leaked unrelated stack term '$term'"
        }
    }

    # Run FastGates in Profile A (configures core.hooksPath = .githooks, validates roadmap).
    & (Join-Path $ProfileADir 'scripts\Invoke-FastGates.ps1')
    if ($LASTEXITCODE -ne 0) { throw 'Invoke-FastGates.ps1 failed in Profile A' }

    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    Push-Location $ProfileADir
    try {
        $null = & agent-ctl plan validate
        if ($LASTEXITCODE -ne 0) { throw 'agent-ctl plan validate failed in Profile A' }
    } finally {
        Pop-Location
    }
    $sw.Stop()
    Write-Host ("    agent-ctl plan validate latency: {0:N1} ms" -f $sw.Elapsed.TotalMilliseconds)

    # Verify UI Acceptance Bench standalone HTML generator.
    $tinyPng = [Convert]::FromBase64String('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=')
    $refPng = Join-Path $TempRoot 'ref.png'
    $candPng = Join-Path $TempRoot 'cand.png'
    $benchHtml = Join-Path $TempRoot 'bench-out.html'
    [System.IO.File]::WriteAllBytes($refPng, $tinyPng)
    [System.IO.File]::WriteAllBytes($candPng, $tinyPng)
    & (Join-Path $ProfileADir 'scripts\New-UiAcceptanceBench.ps1') -Reference $refPng -Candidate $candPng -Output $benchHtml -Title 'Wallet Home'
    Assert-True ((Get-Content -Raw $benchHtml).Contains('data:image/png;base64,')) 'UI bench HTML did not embed PNG data URI'

    # Verify .githooks/pre-commit auto-normalizes CRLF and syncs docs/roadmap.md on commit.
    $task2Path = Join-Path $ProfileADir 'docs\tasks\T-002.md'
    $crlfCard = "---`r`nid: T-002`r`ntitle: Compose Home Screen`r`npriority: P0`r`nstatus: in_progress`r`ndepends_on: [T-001]`r`nupdated: 2026-11-28`r`nsummary: Implement stateless Compose screen`r`n---`r`n"
    [System.IO.File]::WriteAllText($task2Path, $crlfCard, [System.Text.UTF8Encoding]::new($false))
    Invoke-CheckedGit $ProfileADir @('add', '.')
    $atSign = [char]64
    $copilotTrailer = 'Co-authored-by: Copilot <223556219+Copilot' + $atSign + 'users.noreply.github.com>'
    $claudeTrailer = 'Co-Authored-By: Claude Model 1.2 <noreply' + $atSign + 'anthropic.com>'
    $codexTrailer = 'Co-authored-by: Codex <noreply' + $atSign + 'openai.com>'
    $otherTrailer = 'Co-authored-by: Other Person <other' + $atSign + 'example.invalid>'
    Invoke-CheckedGit $ProfileADir ('commit', '-q', '-m', 'feat: bootstrap mobile-wallet and add T-002', '-m', $copilotTrailer, '-m', $claudeTrailer)
    $enabledCommitMessage = (Invoke-CheckedGit $ProfileADir @('log', '-1', '--format=%B')) -join "`n"
    Assert-True ($enabledCommitMessage.Contains($copilotTrailer)) 'commit-msg hook removed the Copilot trailer when enabled'
    Assert-True ($enabledCommitMessage.Contains($claudeTrailer)) 'commit-msg hook removed the Claude trailer when enabled'
    $roadmapAfterCommit = Get-Content -Raw (Join-Path $ProfileADir 'docs\roadmap.md')
    Assert-True ($roadmapAfterCommit.Contains('[`T-002`](./tasks/T-002.md)')) 'pre-commit hook did not sync T-002 into docs/roadmap.md'
    $t2Bytes = [System.IO.File]::ReadAllBytes($task2Path)
    Assert-True (-not ($t2Bytes -contains 13)) 'pre-commit hook did not normalize CRLF -> LF on T-002.md'

    $harnessConfigPath = Join-Path $ProfileADir '.github\harness.toml'
    $harnessConfig = [System.IO.File]::ReadAllText($harnessConfigPath)
    $disabledHarnessConfig = $harnessConfig.Replace('include_copilot_coauthor = true', 'include_copilot_coauthor = false').Replace('include_agent_coauthors = true', 'include_agent_coauthors = false')
    Assert-True ($disabledHarnessConfig.Contains('include_agent_coauthors = false')) 'Profile A agent co-author setting was not found for the disabled-hook test'
    Assert-True ($disabledHarnessConfig -ne $harnessConfig) 'Profile A co-author setting was not found for the disabled-hook test'
    [System.IO.File]::WriteAllText($harnessConfigPath, $disabledHarnessConfig, [System.Text.UTF8Encoding]::new($false))
    $commitMsgTestPath = Join-Path $ProfileADir 'docs\commit-msg-hook-test.txt'
    [System.IO.File]::WriteAllText($commitMsgTestPath, "commit-msg hook test`n", [System.Text.UTF8Encoding]::new($false))
    Invoke-CheckedGit $ProfileADir ('add', '.github\harness.toml', 'docs\commit-msg-hook-test.txt')
    Invoke-CheckedGit $ProfileADir ('commit', '-q', '-m', 'test: strip disabled agent trailers', '-m', $copilotTrailer, '-m', $claudeTrailer, '-m', $codexTrailer, '-m', $otherTrailer)
    $disabledCommitMessage = (Invoke-CheckedGit $ProfileADir @('log', '-1', '--format=%B')) -join "`n"
    Assert-True (-not $disabledCommitMessage.Contains($copilotTrailer)) 'commit-msg hook kept the Copilot trailer when disabled'
    Assert-True (-not $disabledCommitMessage.Contains($claudeTrailer)) 'commit-msg hook kept the Claude trailer when disabled'
    Assert-True (-not $disabledCommitMessage.Contains($codexTrailer)) 'commit-msg hook kept the Codex trailer when disabled'
    Assert-True ($disabledCommitMessage.Contains($otherTrailer)) 'commit-msg hook removed a different co-author trailer'

    # Verify pre-push allows only the configured local and remote branch refs.
    $PushRemoteDir = Join-Path $TempRoot 'push-allowlist.git'
    Invoke-CheckedGit $TempRoot @('init', '--bare', $PushRemoteDir)
    Invoke-CheckedGit $ProfileADir @('remote', 'add', 'push-test', $PushRemoteDir)
    Invoke-CheckedGit $ProfileADir @('branch', 'main')
    Invoke-CheckedGit $ProfileADir @('branch', 'feature/hook-test')
    Invoke-CheckedGit $ProfileADir @('branch', 'bug/hook-test')
    Invoke-CheckedGit $ProfileADir @('branch', 'hotfix/hook-test')
    Invoke-CheckedGit $ProfileADir @('push', 'push-test', 'main:refs/heads/main')
    Invoke-CheckedGit $ProfileADir @('push', 'push-test', 'feature/hook-test:refs/heads/feature/hook-test')
    Invoke-CheckedGit $ProfileADir @('push', 'push-test', 'bug/hook-test:refs/heads/bug/hook-test')
    Invoke-CheckedGit $ProfileADir @('push', 'push-test', 'hotfix/hook-test:refs/heads/hotfix/hook-test')

    Assert-BlockedPush $ProfileADir 'main:refs/heads/other' 'a disallowed destination ref'
    Assert-BlockedPush $ProfileADir 'feat/mobile-bootstrap:refs/heads/feature/disallowed-source' 'a disallowed source ref'
    Invoke-CheckedGit $ProfileADir @('update-ref', 'refs/agents/pre-push-test', 'HEAD')
    Assert-BlockedPush $ProfileADir 'refs/agents/pre-push-test:refs/heads/feature/agent-alias' 'an agent checkpoint ref'
    Assert-BlockedPush $ProfileADir ':refs/heads/main' 'a branch deletion'
    Invoke-CheckedGit $ProfileADir @('tag', 'v0.6.0')
    $previousTagApproval = [Environment]::GetEnvironmentVariable('AGENT_APPROVED_GIT_TAG_PUSH', 'Process')
    try {
        Remove-Item Env:AGENT_APPROVED_GIT_TAG_PUSH -ErrorAction SilentlyContinue
        Assert-BlockedPush $ProfileADir 'refs/tags/v0.6.0:refs/tags/v0.6.0' 'a tag without explicit approval'
        $env:AGENT_APPROVED_GIT_TAG_PUSH = 'refs/tags/v0.6.0'
        Invoke-CheckedGit $ProfileADir @('push', 'push-test', 'refs/tags/v0.6.0:refs/tags/v0.6.0')
        Assert-BlockedPush $ProfileADir ':refs/tags/v0.6.0' 'a tag deletion even with approval'
        Invoke-CheckedGit $ProfileADir @('tag', 'pre-push-test')
        Assert-BlockedPush $ProfileADir 'refs/tags/pre-push-test:refs/tags/pre-push-test' 'a mismatched tag approval'
    }
    finally {
        if ($null -eq $previousTagApproval) { Remove-Item Env:AGENT_APPROVED_GIT_TAG_PUSH -ErrorAction SilentlyContinue }
        else { $env:AGENT_APPROVED_GIT_TAG_PUSH = $previousTagApproval }
    }

    # 3. Profile B: Rust + IaC + copier update 3-way merge verification.
    Write-Host '==> Testing Profile B: Rust + IaC + guardrails + copier update...'
    New-Item -ItemType Directory -Force -Path $ProfileBDir | Out-Null
    Invoke-CheckedGit $ProfileBDir @('init', '-b', 'feat/infra-agent')
    Invoke-CheckedGit $ProfileBDir @('config', 'user.name', 'E2E Runner')
    Invoke-CheckedGit $ProfileBDir @('config', 'user.email', 'e2e@example.invalid')

    & copier copy --trust --defaults `
        -d project_name=edge-gateway `
        -d project_summary="Rust gateway and Terraform infrastructure." `
        -d use_sharded_roadmap=true `
        -d stack_kotlin=none `
        -d stack_rust=true `
        -d stack_python=false `
        -d stack_iac=true `
        -d stack_ts=false `
        -d has_ui=false `
        $TemplateRepo $ProfileBDir
    if ($LASTEXITCODE -ne 0) { throw 'copier copy failed for Profile B' }

    Assert-True (-not (Test-Path (Join-Path $ProfileBDir '.codex\hooks.json'))) 'Default non-Codex profile unexpectedly generated Codex hooks'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir '.agents\skills'))) 'Default non-Codex profile unexpectedly generated Codex skills'
    $profileBHarness = Get-Content -Raw (Join-Path $ProfileBDir '.github\harness.toml')
    Assert-True ($profileBHarness.Contains('include_copilot_coauthor = false')) 'Profile B should default the co-author setting to disabled'
    Assert-True ($profileBHarness.Contains('include_agent_coauthors = false')) 'Profile B should default the agent co-author setting to disabled'
    Assert-True (Test-Path (Join-Path $ProfileBDir '.githooks\commit-msg')) 'Profile B missing commit-msg hook'
    Assert-True (Test-Path (Join-Path $ProfileBDir 'deny.toml')) 'Profile B missing deny.toml'
    Assert-True (Test-Path (Join-Path $ProfileBDir '.github\instructions\rust.instructions.md')) 'Profile B missing rust.instructions.md'
    Assert-True (Test-Path (Join-Path $ProfileBDir '.github\instructions\iac.instructions.md')) 'Profile B missing iac.instructions.md'
    Assert-True (Test-Path (Join-Path $ProfileBDir '.github\skills\task\SKILL.md')) 'Profile B (default lite mode) missing task/SKILL.md'
    Assert-True (Test-Path (Join-Path $ProfileBDir 'docs\decisions.md')) 'Profile B (default lite mode) missing docs/decisions.md'
    Assert-True (Test-Path (Join-Path $ProfileBDir '.github\decision-sequence.toml')) 'Profile B (default lite mode) missing decision sequence'
    Assert-True (Test-Path (Join-Path $ProfileBDir 'docs\QUICKSTART-AGENT.md')) 'Profile B missing docs/QUICKSTART-AGENT.md'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir '.github\skills\learn-init'))) 'Profile B lite mode must not generate learning skills'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir 'docs\learning'))) 'Profile B lite mode must not generate learning curricula'
    $liteAgents = Get-Content -Raw (Join-Path $ProfileBDir 'AGENTS.md')
    Assert-True ($liteAgents.Contains('Planning Workflow (`lite` Mode)')) 'Profile B lite workflow changed unexpectedly'
    Assert-True ($liteAgents.Contains('.github/skills/task/SKILL.md')) 'Profile B lite workflow lost its task skill'
    Assert-True (-not $liteAgents.Contains('Learning Workflow')) 'Profile B lite workflow contains tutor instructions'
    $decisionText = Get-Content -Raw (Join-Path $ProfileBDir 'docs\decisions.md')
    Assert-True ($decisionText.Contains('| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |')) 'lite decision journal header changed unexpectedly'
    $decisionRows = @($decisionText -split "`r?`n" | Where-Object { $_ -match '^\| D-\d{3} \|' })
    $decisionIds = @($decisionRows | ForEach-Object { [regex]::Match($_, 'D-\d{3}').Value })
    Assert-True (($decisionIds -join ',') -ceq 'D-001,D-002,D-003') 'lite decision starter IDs must be unique and increasing across the multi-stack profile'
    Assert-True (@($decisionRows | Where-Object { -not $_.Contains('| proposed |') -or -not $_.Contains('| — |') -or -not $_.Contains('Example:') }).Count -eq 0) 'lite starter rows must be proposed examples with no superseding decision'
    Assert-True ($decisionText.Contains('cargo-deny')) 'docs/decisions.md should include stack-tailored Rust decision example'
    $sequenceBytes = [System.IO.File]::ReadAllBytes((Join-Path $ProfileBDir '.github\decision-sequence.toml'))
    Assert-True (($sequenceBytes -notcontains 13) -and -not ($sequenceBytes.Length -ge 3 -and $sequenceBytes[0] -eq 239 -and $sequenceBytes[1] -eq 187 -and $sequenceBytes[2] -eq 191)) 'decision sequence must use UTF-8 without BOM and LF line endings'
    Assert-True ((Get-Content -Raw (Join-Path $ProfileBDir '.github\decision-sequence.toml')).Trim() -ceq 'next_id = 4') 'multi-stack decision sequence must continue after D-003'
    Push-Location $ProfileBDir
    try {
        & agent-ctl decision validate
        if ($LASTEXITCODE -ne 0) { throw 'generated lite journal failed decision validation' }
    } finally {
        Pop-Location
    }
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir '.github\skills\prd-to-rfc'))) 'Profile B (lite mode) should not generate prd-to-rfc skill'
    $documentationB = Get-Content -Raw (Join-Path $ProfileBDir '.github\instructions\documentation.instructions.md')
    Assert-True ($liteAgents.Contains('Explain unfamiliar terms and acronyms on first use')) 'Profile B missing chat readability guidance'
    Assert-True ($documentationB.Contains('Explain unfamiliar terms and acronyms on first use')) 'Profile B missing English documentation readability guidance'
    Assert-True ($documentationB.Contains('Structural Technical Prose (`en`)')) 'Profile B missing English structural guidance'

    & copier copy --trust --defaults `
        -d project_name=lite-no-decision-log `
        -d include_decision_log=false `
        $TemplateRepo $ProfileLiteNoDecisionDir
    if ($LASTEXITCODE -ne 0) { throw 'copier copy failed for lite opt-out profile' }
    Assert-True (-not (Test-Path (Join-Path $ProfileLiteNoDecisionDir 'docs\decisions.md'))) 'lite opt-out unexpectedly generated docs/decisions.md'
    Assert-True (-not (Test-Path (Join-Path $ProfileLiteNoDecisionDir '.github\decision-sequence.toml'))) 'lite opt-out unexpectedly generated a decision sequence'
    foreach ($rel in @('AGENTS.md', '.github\skills\task\SKILL.md', 'docs\QUICKSTART-AGENT.md')) {
        Assert-True (-not (Get-Content -Raw (Join-Path $ProfileLiteNoDecisionDir $rel)).Contains('docs/decisions.md')) "lite opt-out instructions reference docs/decisions.md in $rel"
    }
    Invoke-CheckedGit $ProfileLiteNoDecisionDir @('init', '-b', 'main')
    Invoke-CheckedGit $ProfileLiteNoDecisionDir @('config', 'user.name', 'E2E Runner')
    Invoke-CheckedGit $ProfileLiteNoDecisionDir @('config', 'user.email', 'e2e@example.invalid')
    Invoke-CheckedGit $ProfileLiteNoDecisionDir @('add', '.')
    Invoke-CheckedGit $ProfileLiteNoDecisionDir @('commit', '-q', '-m', 'chore: opt-out fixture')

    & copier copy --trust --defaults `
        -d project_name=lite-no-starter-rows `
        -d include_starter_examples=false `
        $TemplateRepo $ProfileLiteNoStarterDir
    if ($LASTEXITCODE -ne 0) { throw 'copier copy failed for lite profile without starter rows' }
    $emptyDecisionText = Get-Content -Raw (Join-Path $ProfileLiteNoStarterDir 'docs\decisions.md')
    Assert-True ($emptyDecisionText.Contains('| ID | Date | Status | Decision | Rationale | Rejected Alternative | Superseded By |')) 'empty lite decision journal is missing its table header'
    Assert-True (-not ($emptyDecisionText -match '(?m)^\| D-\d{3} \|')) 'lite profile without starter examples unexpectedly has seeded rows'
    Assert-True ((Get-Content -Raw (Join-Path $ProfileLiteNoStarterDir '.github\decision-sequence.toml')).Trim() -ceq 'next_id = 1') 'empty lite decision journal must start at D-001'
    Invoke-CheckedGit $ProfileLiteNoStarterDir @('init', '-b', 'main')
    Push-Location $ProfileLiteNoStarterDir
    try {
        & agent-ctl decision add --title 'First decision' --rationale 'Test the generated journal' --rejected 'No journal' --status proposed
        if ($LASTEXITCODE -ne 0) { throw 'decision add failed for an empty generated journal' }
        & agent-ctl decision validate
        if ($LASTEXITCODE -ne 0) { throw 'decision validate failed after adding to an empty generated journal' }
    } finally {
        Pop-Location
    }

    # Verify `agent-ctl plan new` scaffolds sequential T-002 card and syncs roadmap.
    Push-Location $ProfileBDir
    try {
        $null = & agent-ctl plan new "Add rate limiter" --priority P1 --sync
        if ($LASTEXITCODE -ne 0) { throw 'agent-ctl plan new failed in Profile B' }
    } finally {
        Pop-Location
    }
    Assert-True (Test-Path (Join-Path $ProfileBDir 'docs\tasks\T-002.md')) 'agent-ctl plan new did not create T-002.md'
    Assert-True ((Get-Content -Raw (Join-Path $ProfileBDir 'docs\roadmap.md')).Contains('[`T-002`](./tasks/T-002.md)')) 'agent-ctl plan new --sync did not update roadmap.md'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir 'CLAUDE.md'))) 'Profile B should not generate CLAUDE.md for the default target'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir '.claude\*'))) 'Profile B should not generate Claude settings or skills for the default target'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir '.codex'))) 'Profile B should not generate Codex hooks or rules for the default target'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir '.agent\rules\harness.md'))) 'Profile B should not generate Antigravity rules for the default target'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir '.opencode\opencode.json'))) 'Profile B should not generate OpenCode config for the default target'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir 'config\konsist'))) 'Profile B should not contain Kotlin Konsist config'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir 'docs\ui-bench'))) 'Profile B should not contain UI bench'
    foreach ($checkRel in ('AGENTS.md', 'scripts\Invoke-FastGates.ps1', 'scripts\fast-gates.sh', '.githooks\commit-msg', '.githooks\pre-commit', '.githooks\pre-push', '.ignore', '.editorconfig')) {
        $txt = Get-Content -Raw -Path (Join-Path $ProfileBDir $checkRel)
        Assert-True (-not $txt.Contains('ty check')) "Profile B file '$checkRel' leaked the Python-only ty checker"
        Assert-True (-not $txt.Contains('python_type_checker')) "Profile B file '$checkRel' leaked the Python-only checker option"
    }

    # Verify the OpenCode target generates its additive configuration without other client-specific profiles.
    Write-Host '==> Testing OpenCode-only profile...'
    New-Item -ItemType Directory -Force -Path $ProfileOpenCodeDir | Out-Null
    & copier copy --trust --defaults `
        -d project_name=opencode-only `
        -d agent_targets=opencode `
        $TemplateRepo $ProfileOpenCodeDir
    if ($LASTEXITCODE -ne 0) { throw 'copier copy failed for OpenCode profile' }
    $openCodeOnlyConfig = Get-Content -Raw (Join-Path $ProfileOpenCodeDir '.opencode\opencode.json') | ConvertFrom-Json
    Assert-True ($openCodeOnlyConfig.skills -contains './.github/skills') 'OpenCode-only config must expose generated skills'
    Assert-True ($openCodeOnlyConfig.instructions -contains '.github/instructions/*.instructions.md') 'OpenCode-only config must expose scoped instructions'
    Assert-True (-not (Test-Path (Join-Path $ProfileOpenCodeDir '.codex'))) 'OpenCode-only profile should not generate Codex hooks or rules'
    Assert-True (-not (Test-Path (Join-Path $ProfileOpenCodeDir '.claude\*'))) 'OpenCode-only profile should not generate Claude settings or skills'
    Assert-OpenCodePermissions $openCodeOnlyConfig 'OpenCode-only' $false
    Assert-EquivalentFiles (Join-Path $ProfileOpenCodeDir '.github\skills') (Join-Path $ProfileOpenCodeDir '.agents\skills') 'OpenCode-only'
    $ProfileOpenCodeIacDir = Join-Path $TempRoot 'opencode-iac'
    & copier copy --trust --defaults -d project_name=opencode-iac -d agent_targets=opencode -d stack_iac=true $TemplateRepo $ProfileOpenCodeIacDir
    if ($LASTEXITCODE -ne 0) { throw 'copier copy failed for OpenCode IaC profile' }
    $openCodeIacConfig = Get-Content -Raw (Join-Path $ProfileOpenCodeIacDir '.opencode\opencode.json') | ConvertFrom-Json
    Assert-OpenCodePermissions $openCodeIacConfig 'OpenCode IaC' $true
    Assert-True (-not (Test-Path (Join-Path $ProfileOpenCodeDir 'CLAUDE.md'))) 'OpenCode-only profile should not generate CLAUDE.md'
    Assert-True (-not (Test-Path (Join-Path $ProfileOpenCodeDir '.agent\rules\harness.md'))) 'OpenCode-only profile should not generate Antigravity rules'

    # 3. Verify Python type-checker selection and failure propagation with a fake uv executable.
    Write-Host '==> Testing Python type-checker profiles (default, ty, both)...'
    $FakeTools = Join-Path $TempRoot 'fake-python-tools'
    New-Item -ItemType Directory -Force -Path $FakeTools | Out-Null
    $RealUv = (Get-Command uv -ErrorAction Stop).Source
    @'
@echo off
echo %*>>"%UV_LOG%"
    if "%UV_FAIL_MATCH%"=="" exit /b 0
    echo %* | findstr /C:"%UV_FAIL_MATCH%" >nul
    if not errorlevel 1 exit /b 23
exit /b 0
'@ | Set-Content -Path (Join-Path $FakeTools 'uv.cmd') -Encoding ascii
    @'
@echo off
echo mypy>>"%PATH_ONLY_LOG%"
exit /b 0
'@ | Set-Content -Path (Join-Path $FakeTools 'mypy.cmd') -Encoding ascii
    @'
@echo off
echo ty>>"%PATH_ONLY_LOG%"
exit /b 0
'@ | Set-Content -Path (Join-Path $FakeTools 'ty.cmd') -Encoding ascii
    $OriginalPath = $env:PATH
    $env:PATH = "$FakeTools;$OriginalPath"
    $env:UV_LOG = Join-Path $TempRoot 'python-checker.log'
    $env:UV_FAIL_MATCH = '__never__'

    foreach ($profile in @(
        @{ Name = 'python-default'; Checker = 'default'; Selected = @('python -I -m mypy .'); Unselected = @('python -I -m ty check'); Failures = @('python -I -m mypy .') },
        @{ Name = 'python-ty'; Checker = 'ty'; Selected = @('python -I -m ty check'); Unselected = @('python -I -m mypy .'); Failures = @('python -I -m ty check') },
        @{ Name = 'python-both'; Checker = 'both'; Selected = @('python -I -m mypy .', 'python -I -m ty check'); Unselected = @(); Failures = @('python -I -m mypy .', 'python -I -m ty check') }
    )) {
        $pythonProfileDir = Join-Path $TempRoot $profile.Name
        $copyArgs = @(
            'copy', '--trust', '--defaults',
            '-d', "project_name=$($profile.Name)",
            '-d', 'stack_python=true'
        )
        if ($profile.Checker -ne 'default') {
            $copyArgs += @('-d', "python_type_checker=$($profile.Checker)")
        }
        $copyArgs += @($TemplateRepo, $pythonProfileDir)
        & copier @copyArgs
        if ($LASTEXITCODE -ne 0) { throw "copier copy failed for $($profile.Name)" }
        Invoke-CheckedGit $pythonProfileDir @('init', '-b', 'main')
        Invoke-CheckedGit $pythonProfileDir @('config', 'user.name', 'Python checker E2E')
        Invoke-CheckedGit $pythonProfileDir @('config', 'user.email', 'e2e@example.invalid')

        $gatePath = Join-Path $pythonProfileDir 'scripts\Invoke-FastGates.ps1'
        $gateText = Get-Content -Raw $gatePath
        $skillText = Get-Content -Raw (Join-Path $pythonProfileDir '.github\skills\verify-python\SKILL.md')
        $instructionsText = Get-Content -Raw (Join-Path $pythonProfileDir '.github\instructions\python.instructions.md')
        Assert-True (-not (Test-Path (Join-Path $pythonProfileDir 'pyproject.toml'))) "$($profile.Name) unexpectedly generated pyproject.toml"
        Assert-True (-not (Test-Path (Join-Path $pythonProfileDir 'uv.lock'))) "$($profile.Name) unexpectedly generated uv.lock"
        Assert-True (-not $skillText.Contains('{%')) "$($profile.Name) skill contains unrendered Jinja"
        Assert-True (-not $instructionsText.Contains('{%')) "$($profile.Name) Python instructions contain unrendered Jinja"
        foreach ($doc in @($skillText, $instructionsText)) {
            foreach ($tachCommand in @('tach check', 'tach check-external')) {
                Assert-True ($doc.Contains("uv run --locked $tachCommand")) "$($profile.Name) documentation omitted locked $tachCommand"
            }
            Assert-True (-not $doc.Contains('`tach check')) "$($profile.Name) documentation invokes global tach"
        }
        foreach ($selected in $profile.Selected) {
            Assert-True ($gateText.Contains("uv run --locked $selected")) "$($profile.Name) omitted selected checker '$selected'"
            Assert-True ($skillText.Contains("uv run --locked $selected")) "$($profile.Name) skill omitted selected checker '$selected'"
            Assert-True ($instructionsText.Contains("uv run --locked $selected")) "$($profile.Name) instructions omitted selected checker '$selected'"
        }
        foreach ($unselected in $profile.Unselected) {
            Assert-True (-not $gateText.Contains("uv run --locked $unselected")) "$($profile.Name) included unselected checker '$unselected'"
            Assert-True (-not $skillText.Contains("uv run --locked $unselected")) "$($profile.Name) skill included unselected checker '$unselected'"
            Assert-True (-not $instructionsText.Contains("uv run --locked $unselected")) "$($profile.Name) instructions included unselected checker '$unselected'"
        }

        # This test fixture enables the gate; Copier itself must not emit project configuration.
        Set-Content -Path (Join-Path $pythonProfileDir 'pyproject.toml') -Value '[project]' -Encoding utf8
        [System.IO.File]::WriteAllText($env:UV_LOG, '')
        $env:UV_FAIL_MATCH = '__never__'
        Push-Location $pythonProfileDir
        try {
            & (Get-Process -Id $PID).Path -NoLogo -NoProfile -File $gatePath
            Assert-True ($LASTEXITCODE -eq 0) "$($profile.Name) FastGates failed with successful fake checkers"
        } finally {
            Pop-Location
        }
        $successLog = Get-Content -Raw $env:UV_LOG
        $successLines = @(Get-Content $env:UV_LOG)
        foreach ($tachCommand in @('tach check', 'tach check-external')) {
            Assert-True ($successLines -contains "run --locked $tachCommand") "$($profile.Name) did not execute locked $tachCommand"
        }
        foreach ($selected in $profile.Selected) {
            Assert-True ($successLog.Contains("run --locked $selected")) "$($profile.Name) did not execute '$selected'"
        }
        foreach ($unselected in $profile.Unselected) {
            Assert-True (-not $successLog.Contains("run --locked $unselected")) "$($profile.Name) executed unselected checker '$unselected'"
        }

        $tachConfig = Join-Path $pythonProfileDir 'tach.toml'
        Move-Item -LiteralPath $tachConfig -Destination "$tachConfig.disabled"
        [System.IO.File]::WriteAllText($env:UV_LOG, '')
        & (Get-Process -Id $PID).Path -NoLogo -NoProfile -File $gatePath
        Assert-True ($LASTEXITCODE -eq 0) "$($profile.Name) FastGates failed without tach.toml"
        $noTachLog = Get-Content -Raw $env:UV_LOG
        Assert-True (-not $noTachLog.Contains('run --locked tach ')) "$($profile.Name) ran tach without tach.toml"
        Move-Item -LiteralPath "$tachConfig.disabled" -Destination $tachConfig

        foreach ($failure in (@('tach check', 'tach check-external') + $profile.Failures)) {
            [System.IO.File]::WriteAllText($env:UV_LOG, '')
            $env:UV_FAIL_MATCH = $failure
            Push-Location $pythonProfileDir
            try {
                & (Get-Process -Id $PID).Path -NoLogo -NoProfile -File $gatePath
                $gateExit = $LASTEXITCODE
            } finally {
                Pop-Location
            }
            Assert-True ($gateExit -ne 0) "$($profile.Name) hid the failing checker '$failure'"
            $failureLog = Get-Content -Raw $env:UV_LOG
            Assert-True ($failureLog.Contains("run --locked $failure")) "$($profile.Name) did not invoke failing checker '$failure'"
            if ($failure -eq 'tach check') {
                Assert-True (-not (@(Get-Content $env:UV_LOG) -contains 'run --locked tach check-external')) "$($profile.Name) continued after tach check failed"
            }
            if ($profile.Checker -eq 'both' -and $failure -eq 'python -I -m mypy .') {
                Assert-True (-not $failureLog.Contains('run --locked python -I -m ty check')) 'both continued after mypy failed'
            }
        }
    }

    # A PATH-only checker must not satisfy Python module execution in uv's project environment.
    $pathOnlyDir = Join-Path $TempRoot 'python-path-only'
    New-Item -ItemType Directory -Force -Path $pathOnlyDir | Out-Null
    @'
[project]
name = "checker-path-only-probe"
version = "0.1.0"
requires-python = ">=3.9"
dependencies = []

[tool.uv]
package = false
'@ | Set-Content -Path (Join-Path $pathOnlyDir 'pyproject.toml') -Encoding utf8
    $env:PATH_ONLY_LOG = Join-Path $pathOnlyDir 'invoked.log'
    $hadProjectEnvironment = Test-Path Env:\UV_PROJECT_ENVIRONMENT
    $originalProjectEnvironment = $env:UV_PROJECT_ENVIRONMENT
    $hadCacheDirectory = Test-Path Env:\UV_CACHE_DIR
    $originalCacheDirectory = $env:UV_CACHE_DIR
    $env:UV_PROJECT_ENVIRONMENT = Join-Path $pathOnlyDir '.venv'
    $env:UV_CACHE_DIR = Join-Path $pathOnlyDir 'cache'
    [System.IO.File]::WriteAllText($env:PATH_ONLY_LOG, '')
    Push-Location $pathOnlyDir
    try {
        & $RealUv lock --offline *> $null
        Assert-True ($LASTEXITCODE -eq 0) 'uv could not create the isolated PATH-only regression lockfile'
        & $RealUv run --locked --offline python -I -c "print('ok')" *> $null
        Assert-True ($LASTEXITCODE -eq 0) 'uv could not run Python in the isolated PATH-only regression environment'
        foreach ($checker in @('mypy', 'ty')) {
            Assert-True ($null -ne (Get-Command $checker -ErrorAction SilentlyContinue)) "PATH-only $checker fixture was not on PATH"
            & $RealUv run --locked --offline python -I -m $checker --version *> $null
            Assert-True ($LASTEXITCODE -ne 0) "PATH-only $checker incorrectly satisfied Python module execution"
            Assert-True ((Get-Item $env:PATH_ONLY_LOG).Length -eq 0) "Python module execution invoked PATH-only $checker"
        }
    } finally {
        Pop-Location
        if ($hadProjectEnvironment) {
            $env:UV_PROJECT_ENVIRONMENT = $originalProjectEnvironment
        } else {
            Remove-Item Env:\UV_PROJECT_ENVIRONMENT -ErrorAction SilentlyContinue
        }
        if ($hadCacheDirectory) {
            $env:UV_CACHE_DIR = $originalCacheDirectory
        } else {
            Remove-Item Env:\UV_CACHE_DIR -ErrorAction SilentlyContinue
        }
    }
    Remove-Item Env:\PATH_ONLY_LOG

    $env:PATH = $OriginalPath
    Remove-Item Env:\UV_LOG
    Remove-Item Env:\UV_FAIL_MATCH
    Write-Host '    Python checker selection and failure propagation passed.'

    # 4. Profile C: Learn mode with every beginner track enabled.
    Write-Host '==> Testing Profile C: Learn mode and selected curricula...'
    $ProfileLearnDir = Join-Path $TempRoot 'learning-tracks'
    New-Item -ItemType Directory -Force -Path $ProfileLearnDir | Out-Null
    Invoke-CheckedGit $ProfileLearnDir @('init', '-b', 'main')
    Invoke-CheckedGit $ProfileLearnDir @('config', 'user.name', 'E2E Runner')
    Invoke-CheckedGit $ProfileLearnDir @('config', 'user.email', 'e2e@example.invalid')
    & copier copy --trust --defaults `
        -d project_name=learning-tracks `
        -d workflow_mode=learn `
        -d docs_language=uk `
        -d learn_git=true `
        -d learn_docker=true `
        -d learn_c=true `
        -d learn_python=true `
        -d learn_rust=true `
        -d learn_zig=true `
        -d use_sharded_roadmap=true `
        $TemplateRepo $ProfileLearnDir
    if ($LASTEXITCODE -ne 0) { throw 'copier copy failed for Learn profile' }

    foreach ($rel in @(
        '.github\skills\learn-init\SKILL.md',
        '.github\skills\lab\SKILL.md',
        '.github\skills\hint\SKILL.md',
        '.github\skills\check\SKILL.md',
        'docs\learning\README.md',
        'docs\decisions.md',
        'docs\QUICKSTART-AGENT.md'
    )) {
        Assert-True (Test-Path (Join-Path $ProfileLearnDir $rel)) "Learn profile missing expected file: $rel"
    }
    $learningCatalog = Get-Content -Raw (Join-Path $ProfileLearnDir 'docs\learning\README.md')
    foreach ($topic in @('## Git:', '## Docker:', '## C:', '## Python:', '## Rust:', '## Zig:')) {
        Assert-True ($learningCatalog.Contains($topic)) "Learn curriculum is missing track '$topic'"
    }
    $learnAgents = Get-Content -Raw (Join-Path $ProfileLearnDir 'AGENTS.md')
    Assert-True ($learnAgents.Contains('Learning Workflow')) 'Learn profile is missing tutor instructions'
    Assert-True ($learnAgents.Contains('Fast Preflight Gates')) 'Learn profile is missing shared fast-gate instructions'
    Assert-True (-not (Test-Path (Join-Path $ProfileLearnDir '.github\decision-sequence.toml'))) 'Learn mode must not generate the lite decision sequence'
    Assert-True ((Get-Content -Raw (Join-Path $ProfileLearnDir 'docs\decisions.md')).Contains('| Дата | Рішення |')) 'Learn mode decision journal changed from its existing format'

    & (Join-Path $ProfileLearnDir 'scripts\Invoke-FastGates.ps1')
    if ($LASTEXITCODE -ne 0) { throw 'Invoke-FastGates.ps1 failed in Learn profile' }

    # 5. Verify Learn mode generates only explicitly selected courses.
    $ProfileLearnPythonDir = Join-Path $TempRoot 'learning-python-zig'
    & copier copy --trust --defaults `
        -d project_name=learning-python-zig `
        -d workflow_mode=learn `
        -d docs_language=uk `
        -d learn_python=true `
        -d learn_zig=true `
        $TemplateRepo $ProfileLearnPythonDir
    if ($LASTEXITCODE -ne 0) { throw 'copier copy failed for Python+Zig Learn profile' }
    $pythonOnlyCatalog = Get-Content -Raw (Join-Path $ProfileLearnPythonDir 'docs\learning\README.md')
    foreach ($topic in @('## Python:', '## Zig:')) {
        Assert-True ($pythonOnlyCatalog.Contains($topic)) "Python+Zig Learn profile is missing track '$topic'"
    }
    foreach ($topic in @('## Git:', '## Docker:', '## C:', '## Rust:')) {
        Assert-True (-not $pythonOnlyCatalog.Contains($topic)) "Python+Zig Learn profile unexpectedly contains '$topic'"
    }

    # 6. A legacy project without a roadmap gets actionable guidance, not broken lesson commands.
    $ProfileLearnNoRoadmap = Join-Path $TempRoot 'learning-no-roadmap'
    & copier copy --trust --defaults `
        -d project_name=learning-no-roadmap `
        -d workflow_mode=learn `
        -d use_sharded_roadmap=false `
        -d learn_git=true `
        $TemplateRepo $ProfileLearnNoRoadmap
    if ($LASTEXITCODE -ne 0) { throw 'copier copy failed for Learn profile without roadmap' }
    Assert-True (-not (Test-Path (Join-Path $ProfileLearnNoRoadmap 'docs\roadmap.md'))) 'Learn profile without roadmap unexpectedly generated roadmap files'
    $learnInitWithoutRoadmap = Get-Content -Raw (Join-Path $ProfileLearnNoRoadmap '.github\skills\learn-init\SKILL.md')
    Assert-True ($learnInitWithoutRoadmap.Contains('copier update -d use_sharded_roadmap=true')) 'Learn profile without roadmap lacks actionable recovery guidance'

    # 7. Verify comma-separated targets can select Claude without Antigravity.
    $ProfileCDir = Join-Path $TempRoot 'claude-targets'
    & copier copy --trust --defaults `
        -d project_name=claude-targets `
        -d 'agent_targets= ALL, github ' `
        $TemplateRepo $ProfileCDir
    if ($LASTEXITCODE -ne 0) { throw 'copier copy failed for comma-separated agent targets' }
    Assert-True (Test-Path (Join-Path $ProfileCDir 'CLAUDE.md')) 'normalized all target should generate CLAUDE.md'
    Assert-True (Test-Path (Join-Path $ProfileCDir '.agent\rules\harness.md')) 'normalized all target should generate Antigravity rules'

    # Test pre-tool-use blocking in Profile B (including path/wrapper/alias bypasses).
    Push-Location $ProfileBDir
    try {
        $denyDestroy = '{"toolName":"powershell","toolArgs":{"command":"sudo /usr/bin/terraform destroy"}}' | & agent-ctl hook pre-tool-use
        Assert-True (($denyDestroy -join '').Contains('"permissionDecision":"deny"')) 'pre-tool-use failed to block sudo /usr/bin/terraform destroy'

        $denyAutoApprove = '{"toolName":"bash","toolArgs":{"command":"terraform apply -auto-approve"}}' | & agent-ctl hook pre-tool-use
        Assert-True (($denyAutoApprove -join '').Contains('"permissionDecision":"deny"')) 'pre-tool-use failed to block terraform apply -auto-approve'

        $denyKill = '{"toolName":"powershell","toolArgs":{"command":"if ($true) { Stop-Process -ProcessName cargo }"}}' | & agent-ctl hook pre-tool-use
        Assert-True (($denyKill -join '').Contains('"permissionDecision":"deny"')) 'pre-tool-use failed to block Stop-Process -ProcessName'

        $allowFmt = '{"toolName":"bash","toolArgs":{"command":"terraform fmt -check -recursive"}}' | & agent-ctl hook pre-tool-use
        Assert-True ([string]::IsNullOrWhiteSpace(($allowFmt -join ''))) 'pre-tool-use unexpectedly blocked terraform fmt'
    } finally {
        Pop-Location
    }

    # Add a local project customization in Profile B's AGENTS.md and commit clean tree.
    $agentsB = Join-Path $ProfileBDir 'AGENTS.md'
    Add-Content -Path $agentsB -Value "`n## Local Project Note`n- Gateway listens on port 8443 in dev.`n"
    $decisionsPath = Join-Path $ProfileBDir 'docs\decisions.md'
    $decisionSequencePath = Join-Path $ProfileBDir '.github\decision-sequence.toml'
    $preservedDecisions = "# Architecture & Technical Decisions — edge-gateway`n`n| Date | Decision | Rationale | Rejected Alternative |`n|---|---|---|---|`n| 2025-03-04 | Existing local decision | Preserve this local decision during update | Replace it without review |`n"
    Set-Content -LiteralPath $decisionsPath -Value $preservedDecisions -Encoding utf8 -NoNewline
    Set-Content -LiteralPath $decisionSequencePath -Value "next_id = 41`n" -Encoding ascii -NoNewline
    & (Join-Path $ProfileBDir 'scripts\Invoke-FastGates.ps1')
    Invoke-CheckedGit $ProfileBDir @('add', '.')
    Invoke-CheckedGit $ProfileBDir ('commit', '-q', '-m', 'chore: initial harness + local note')

    # Advance upstream template to v0.2.0 and run `copier update` in Profile B.
    $iacInstrTemplate = Join-Path $TemplateRepo 'template\.github\instructions\{% if stack_iac %}iac.instructions.md{% endif %}'
    Add-Content -Path $iacInstrTemplate -Value "`n- Keep state backends encrypted at rest.`n"
    Invoke-CheckedGit $TemplateRepo @('add', '.')
    Invoke-CheckedGit $TemplateRepo ('commit', '-q', '-m', 'feat: add encrypted backend rule in v0.2.0')
    Invoke-CheckedGit $TemplateRepo @('tag', 'v0.2.0')

    Push-Location $ProfileBDir
    try {
        $updateOutput = & copier update --trust --defaults -d include_decision_log=false 2>&1
        $updateExitCode = $LASTEXITCODE
        if ($updateExitCode -ne 0) { throw "copier update failed in Profile B ($updateExitCode): $($updateOutput -join [Environment]::NewLine)" }
    } finally {
        Pop-Location
    }

    $updatedIacInstr = Get-Content -Raw (Join-Path $ProfileBDir '.github\instructions\iac.instructions.md')
    Assert-True ($updatedIacInstr.Contains('Keep state backends encrypted at rest.')) 'copier update did not apply v0.2.0 upstream change'

    $updatedAgentsB = Get-Content -Raw $agentsB
    Assert-True ($updatedAgentsB.Contains('Gateway listens on port 8443 in dev.')) 'copier update overwrote local AGENTS.md customization'
    Assert-True ((Get-Content -Raw $decisionsPath).TrimEnd() -ceq $preservedDecisions.TrimEnd()) 'Copier update changed or removed the existing decision journal when opting out'
    Assert-True ((Get-Content -Raw $decisionSequencePath).Trim() -ceq 'next_id = 41') 'Copier update changed or removed the existing decision sequence when opting out'
    Assert-True (-not $updatedAgentsB.Contains('docs/decisions.md')) 'lite opt-out AGENTS.md still instructs agents to edit a decision journal'
    Assert-True (-not (Get-Content -Raw (Join-Path $ProfileBDir '.github\skills\task\SKILL.md')).Contains('docs/decisions.md')) 'lite opt-out task skill still instructs agents to edit a decision journal'
    Assert-True (-not (Get-Content -Raw (Join-Path $ProfileBDir 'docs\QUICKSTART-AGENT.md')).Contains('docs/decisions.md')) 'lite opt-out quickstart still references a decision journal'

    $updatedAnswers = Get-Content -Raw (Join-Path $ProfileBDir '.copier-answers.yml')
    Assert-True ($updatedAnswers.Contains('v0.2.0')) '.copier-answers.yml did not advance to v0.2.0'
    Assert-True ($updatedAnswers.Contains('include_decision_log: false')) '.copier-answers.yml did not record the lite decision-log opt-out'

    Push-Location $ProfileLiteNoDecisionDir
    try {
        & copier update --trust --defaults -d include_decision_log=true
        if ($LASTEXITCODE -ne 0) { throw 'copier update failed when enabling the decision log' }
        Assert-True (-not (Test-Path 'docs\decisions.md')) 'Copier update must not initialize a journal'
        Assert-True (-not (Test-Path '.github\decision-sequence.toml')) 'Copier update must not initialize a sequence'
        & agent-ctl decision init --confirm-no-previous-ids
        if ($LASTEXITCODE -ne 0) { throw 'decision init failed after enabling the journal' }
        & agent-ctl decision validate
        if ($LASTEXITCODE -ne 0) { throw 'initialized journal failed validation' }
    } finally {
        Pop-Location
    }

    Write-Host '==> All E2E checks (Profile A, Profile B, pre-commit, pre-push, guardrails, copier update) PASSED!'
} finally {
    foreach ($name in $GitEnvironment.Keys) {
        [Environment]::SetEnvironmentVariable($name, $PreviousGitEnvironment[$name], 'Process')
    }
    if (Test-Path $TempRoot) {
        Remove-Item -Recurse -Force $TempRoot
    }
}
