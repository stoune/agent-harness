[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$RepoRoot = Split-Path -Parent $PSScriptRoot
$TempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("agent-harness-e2e-" + [Guid]::NewGuid().ToString('N').Substring(0, 8))

function Assert-True([bool]$Condition, [string]$Message) {
    if (-not $Condition) {
        throw "ASSERTION FAILED: $Message"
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

try {
    New-Item -ItemType Directory -Force -Path $TempRoot | Out-Null
    $TemplateRepo = Join-Path $TempRoot 'template-src'
    $ProfileADir  = Join-Path $TempRoot 'kotlin-android-ui'
    $ProfileBDir  = Join-Path $TempRoot 'rust-iac'

    # 1. Stage a clean git-tagged copy of the template so `copier update` can resolve VCS tags.
    New-Item -ItemType Directory -Force -Path $TemplateRepo | Out-Null
    Copy-Item -Path (Join-Path $RepoRoot 'copier.yml') -Destination $TemplateRepo
    Copy-Item -Recurse -Path (Join-Path $RepoRoot 'template') -Destination (Join-Path $TemplateRepo 'template')

    Invoke-CheckedGit $TemplateRepo @('init', '-b', 'main')
    Invoke-CheckedGit $TemplateRepo @('config', 'user.name', 'E2E Runner')
    Invoke-CheckedGit $TemplateRepo @('config', 'user.email', 'e2e@example.invalid')
    Invoke-CheckedGit $TemplateRepo @('add', '.')
    Invoke-CheckedGit $TemplateRepo @('commit', '-q', '-m', 'chore: initial template v0.1.0')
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
        'CLAUDE.md',
        '.claude\settings.json',
        '.agent\rules\harness.md',
        '.github\harness.toml',
        '.github\hooks\guardrails.json',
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
    $standardAgents = Get-Content -Raw (Join-Path $ProfileADir 'AGENTS.md')
    Assert-True ($standardAgents.Contains('Planning Workflow (`standard` Mode)')) 'Profile A standard workflow changed unexpectedly'
    Assert-True (-not $standardAgents.Contains('Learning Workflow')) 'Profile A standard workflow contains tutor instructions'
    Assert-True ((Get-Content -Raw (Join-Path $ProfileADir 'CLAUDE.md')).Trim() -eq '@AGENTS.md') 'CLAUDE.md must import AGENTS.md'
    $claudeSettings = Get-Content -Raw (Join-Path $ProfileADir '.claude\settings.json') | ConvertFrom-Json
    Assert-True ($claudeSettings.hooks.PreToolUse[0].hooks[0].command.Contains('agent-ctl hook pre-tool-use')) 'Claude settings must invoke the native pre-tool-use guardrail'
    $antigravityRule = Get-Content -Raw (Join-Path $ProfileADir '.agent\rules\harness.md')
    Assert-True ($antigravityRule.Contains('trigger: always_on')) 'Antigravity rule must declare its always_on trigger'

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

    $forbiddenTermsA = @('pyproject.toml', 'ruff', 'mypy', '.venv', 'tach', 'Cargo.toml', 'cargo ', 'clippy', 'deny.toml', 'terraform', 'biome')
    foreach ($checkRel in @('AGENTS.md', 'scripts\Invoke-FastGates.ps1', 'scripts\fast-gates.sh', '.githooks\pre-commit', '.ignore', '.editorconfig')) {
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
    Invoke-CheckedGit $ProfileADir @('commit', '-q', '-m', 'feat: bootstrap mobile-wallet and add T-002')
    $roadmapAfterCommit = Get-Content -Raw (Join-Path $ProfileADir 'docs\roadmap.md')
    Assert-True ($roadmapAfterCommit.Contains('[`T-002`](./tasks/T-002.md)')) 'pre-commit hook did not sync T-002 into docs/roadmap.md'
    $t2Bytes = [System.IO.File]::ReadAllBytes($task2Path)
    Assert-True (-not ($t2Bytes -contains 13)) 'pre-commit hook did not normalize CRLF -> LF on T-002.md'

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

    Assert-True (Test-Path (Join-Path $ProfileBDir 'deny.toml')) 'Profile B missing deny.toml'
    Assert-True (Test-Path (Join-Path $ProfileBDir '.github\instructions\rust.instructions.md')) 'Profile B missing rust.instructions.md'
    Assert-True (Test-Path (Join-Path $ProfileBDir '.github\instructions\iac.instructions.md')) 'Profile B missing iac.instructions.md'
    Assert-True (Test-Path (Join-Path $ProfileBDir '.github\skills\task\SKILL.md')) 'Profile B (default lite mode) missing task/SKILL.md'
    Assert-True (Test-Path (Join-Path $ProfileBDir 'docs\decisions.md')) 'Profile B (default lite mode) missing docs/decisions.md'
    Assert-True (Test-Path (Join-Path $ProfileBDir 'docs\QUICKSTART-AGENT.md')) 'Profile B missing docs/QUICKSTART-AGENT.md'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir '.github\skills\learn-init'))) 'Profile B lite mode must not generate learning skills'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir 'docs\learning'))) 'Profile B lite mode must not generate learning curricula'
    $liteAgents = Get-Content -Raw (Join-Path $ProfileBDir 'AGENTS.md')
    Assert-True ($liteAgents.Contains('Planning Workflow (`lite` Mode)')) 'Profile B lite workflow changed unexpectedly'
    Assert-True ($liteAgents.Contains('.github/skills/task/SKILL.md')) 'Profile B lite workflow lost its task skill'
    Assert-True (-not $liteAgents.Contains('Learning Workflow')) 'Profile B lite workflow contains tutor instructions'
    Assert-True ((Get-Content -Raw (Join-Path $ProfileBDir 'docs\decisions.md')).Contains('cargo-deny')) 'docs/decisions.md should include stack-tailored Rust decision example'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir '.github\skills\prd-to-rfc'))) 'Profile B (lite mode) should not generate prd-to-rfc skill'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir '.github\instructions\documentation.instructions.md'))) 'Profile B (docs_language=en) should not generate documentation.instructions.md'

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
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir '.claude\settings.json'))) 'Profile B should not generate Claude settings for the default target'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir '.agent\rules\harness.md'))) 'Profile B should not generate Antigravity rules for the default target'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir 'config\konsist'))) 'Profile B should not contain Kotlin Konsist config'
    Assert-True (-not (Test-Path (Join-Path $ProfileBDir 'docs\ui-bench'))) 'Profile B should not contain UI bench'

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
    & (Join-Path $ProfileBDir 'scripts\Invoke-FastGates.ps1')
    Invoke-CheckedGit $ProfileBDir @('add', '.')
    Invoke-CheckedGit $ProfileBDir @('commit', '-q', '-m', 'chore: initial harness + local note')

    # Advance upstream template to v0.2.0 and run `copier update` in Profile B.
    $iacInstrTemplate = Join-Path $TemplateRepo 'template\.github\instructions\{% if stack_iac %}iac.instructions.md{% endif %}'
    Add-Content -Path $iacInstrTemplate -Value "`n- Keep state backends encrypted at rest.`n"
    Invoke-CheckedGit $TemplateRepo @('add', '.')
    Invoke-CheckedGit $TemplateRepo @('commit', '-q', '-m', 'feat: add encrypted backend rule in v0.2.0')
    Invoke-CheckedGit $TemplateRepo @('tag', 'v0.2.0')

    Push-Location $ProfileBDir
    try {
        & copier update --trust --defaults
        if ($LASTEXITCODE -ne 0) { throw 'copier update failed in Profile B' }
    } finally {
        Pop-Location
    }

    $updatedIacInstr = Get-Content -Raw (Join-Path $ProfileBDir '.github\instructions\iac.instructions.md')
    Assert-True ($updatedIacInstr.Contains('Keep state backends encrypted at rest.')) 'copier update did not apply v0.2.0 upstream change'

    $updatedAgentsB = Get-Content -Raw $agentsB
    Assert-True ($updatedAgentsB.Contains('Gateway listens on port 8443 in dev.')) 'copier update overwrote local AGENTS.md customization'

    $updatedAnswers = Get-Content -Raw (Join-Path $ProfileBDir '.copier-answers.yml')
    Assert-True ($updatedAnswers.Contains('v0.2.0')) '.copier-answers.yml did not advance to v0.2.0'

    Write-Host '==> All E2E checks (Profile A, Profile B, pre-commit, guardrails, copier update) PASSED!'
} finally {
    if (Test-Path $TempRoot) {
        Remove-Item -Recurse -Force $TempRoot
    }
}
