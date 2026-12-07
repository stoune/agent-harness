[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$RepoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).ProviderPath
$TargetRoot = Join-Path $RepoRoot 'agent-ctl\target'
$AgentCtl = Join-Path $TargetRoot 'release\agent-ctl.exe'
$Copier = Get-Command copier -ErrorAction Stop
$Git = Get-Command git -ErrorAction Stop
$WorkspaceRoot = Join-Path $TargetRoot 'test-workspaces'
$FixturePrefix = 'privacy-hook-'
$Fixture = $null
$CreatedWorkspaceRoot = $false

$OriginalPath = [Environment]::GetEnvironmentVariable('PATH', 'Process')
$OriginalHome = [Environment]::GetEnvironmentVariable('HOME', 'Process')
$OriginalUserProfile = [Environment]::GetEnvironmentVariable('USERPROFILE', 'Process')
$OriginalApproval = [Environment]::GetEnvironmentVariable('AGENT_APPROVED_GIT_IDENTITIES', 'Process')
$OriginalGitEnvironment = @{}
Get-ChildItem Env: | Where-Object { $_.Name -like 'GIT_*' } | ForEach-Object {
    $OriginalGitEnvironment[$_.Name] = $_.Value
}

function Assert-True([bool]$Condition, [string]$Message) {
    if (-not $Condition) {
        throw $Message
    }
}

function Invoke-NativeCapture(
    [string]$FilePath,
    [string[]]$Arguments,
    [string]$WorkingDirectory
) {
    $savedErrorActionPreference = $ErrorActionPreference
    try {
        $ErrorActionPreference = 'Continue'
        Push-Location -LiteralPath $WorkingDirectory
        try {
            $rawOutput = @(& $FilePath @Arguments 2>&1)
            $exitCode = $LASTEXITCODE
        } finally {
            Pop-Location
        }
    } finally {
        $ErrorActionPreference = $savedErrorActionPreference
    }

    [pscustomobject]@{
        Code = $exitCode
        Output = [string]::Join("`n", @($rawOutput | ForEach-Object { $_.ToString() }))
    }
}

function Invoke-CheckedGit([string[]]$Arguments) {
    $gitArguments = @('-C', $Fixture) + $Arguments
    $result = Invoke-NativeCapture $Git.Source $gitArguments $RepoRoot
    if ($result.Code -ne 0) {
        throw "git $($Arguments -join ' ') failed with exit code $($result.Code): $($result.Output)"
    }
    return $result
}

function Invoke-PreCommitHook([AllowNull()][string]$Approval) {
    if ($null -eq $Approval) {
        Remove-Item Env:\AGENT_APPROVED_GIT_IDENTITIES -ErrorAction SilentlyContinue
    } else {
        $env:AGENT_APPROVED_GIT_IDENTITIES = $Approval
    }

    $gitArguments = '-C', $Fixture, 'hook', 'run', 'pre-commit'
    Invoke-NativeCapture $Git.Source $gitArguments $RepoRoot
}

function Get-ResolvedPath([string]$Path) {
    (Resolve-Path -LiteralPath $Path -ErrorAction Stop).ProviderPath
}

function Assert-NotReparsePoint([string]$Path, [string]$Description) {
    $item = Get-Item -LiteralPath $Path -Force -ErrorAction Stop
    Assert-True (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -eq 0) "Refusing to use a reparse-point $Description."
}

function Test-SamePath([string]$Left, [string]$Right) {
    $leftPath = [IO.Path]::GetFullPath($Left).TrimEnd([char[]]@('\', '/'))
    $rightPath = [IO.Path]::GetFullPath($Right).TrimEnd([char[]]@('\', '/'))
    [string]::Equals($leftPath, $rightPath, [StringComparison]::OrdinalIgnoreCase)
}

function Assert-TargetRoot {
    $resolvedRepo = Get-ResolvedPath $RepoRoot
    $agentCtlRoot = Join-Path $RepoRoot 'agent-ctl'
    Assert-NotReparsePoint $agentCtlRoot 'agent-ctl directory'
    $resolvedAgentCtl = Get-ResolvedPath $agentCtlRoot
    Assert-True (Test-SamePath (Split-Path -Parent $resolvedAgentCtl) $resolvedRepo) 'Refusing to use an agent-ctl directory outside the repository.'

    Assert-NotReparsePoint $TargetRoot 'agent-ctl target directory'
    $resolvedTarget = Get-ResolvedPath $TargetRoot
    Assert-True (Test-SamePath (Split-Path -Parent $resolvedTarget) $resolvedAgentCtl) 'Refusing to use a target directory outside agent-ctl.'
}

function Assert-WorkspaceParent {
    Assert-TargetRoot
    Assert-NotReparsePoint $WorkspaceRoot 'test-workspaces directory'
    $resolvedTarget = Get-ResolvedPath $TargetRoot
    $resolvedWorkspace = Get-ResolvedPath $WorkspaceRoot
    Assert-True (Test-SamePath (Split-Path -Parent $resolvedWorkspace) $resolvedTarget) 'Refusing to use a workspace parent outside agent-ctl/target.'
    Assert-True ((Split-Path -Leaf $resolvedWorkspace) -eq 'test-workspaces') 'Refusing to use an unexpected workspace parent.'
}

function Assert-PrivacyFixturePath([bool]$MustExist) {
    Assert-WorkspaceParent
    $resolvedWorkspace = Get-ResolvedPath $WorkspaceRoot
    $fixtureName = Split-Path -Leaf $Fixture
    Assert-True ($fixtureName.StartsWith($FixturePrefix, [StringComparison]::OrdinalIgnoreCase)) 'Refusing to use a fixture without the expected privacy-hook- prefix.'
    Assert-True (Test-SamePath (Split-Path -Parent $Fixture) $resolvedWorkspace) 'Refusing to use a fixture outside its validated parent.'

    if (Test-Path -LiteralPath $Fixture) {
        Assert-NotReparsePoint $Fixture 'privacy hook fixture'
        $resolvedFixture = Get-ResolvedPath $Fixture
        Assert-True (Test-SamePath (Split-Path -Parent $resolvedFixture) $resolvedWorkspace) 'Refusing to use a fixture redirected outside its validated parent.'
    } elseif ($MustExist) {
        throw 'Expected the isolated privacy hook fixture to exist.'
    }
}

function Remove-PrivacyFixtureSafely {
    if ([string]::IsNullOrWhiteSpace($Fixture) -or -not (Test-Path -LiteralPath $WorkspaceRoot -PathType Container)) {
        return
    }

    if (-not (Test-Path -LiteralPath $Fixture)) {
        return
    }

    Assert-PrivacyFixturePath $true
    $resolvedFixture = Get-ResolvedPath $Fixture
    Remove-Item -LiteralPath $resolvedFixture -Recurse -Force
}

function Remove-WorkspaceParentSafely {
    if (-not $CreatedWorkspaceRoot -or -not (Test-Path -LiteralPath $WorkspaceRoot -PathType Container)) {
        return
    }

    Assert-WorkspaceParent
    $resolvedWorkspace = Get-ResolvedPath $WorkspaceRoot
    if (-not (Get-ChildItem -LiteralPath $resolvedWorkspace -Force)) {
        Remove-Item -LiteralPath $resolvedWorkspace -Force
    }
}

$testFailure = $null

try {
    Assert-True (Test-Path -LiteralPath $AgentCtl -PathType Leaf) 'Build the standalone agent-ctl release executable before this test.'
    Assert-True (Test-Path -LiteralPath $TargetRoot -PathType Container) 'Expected the existing agent-ctl target directory.'
    Assert-TargetRoot

    foreach ($name in @($OriginalGitEnvironment.Keys)) {
        Remove-Item -LiteralPath "Env:\$name" -ErrorAction SilentlyContinue
    }

    if (-not (Test-Path -LiteralPath $WorkspaceRoot -PathType Container)) {
        New-Item -ItemType Directory -Path $WorkspaceRoot | Out-Null
        $CreatedWorkspaceRoot = $true
    }
    Assert-WorkspaceParent
    $resolvedWorkspace = Get-ResolvedPath $WorkspaceRoot
    $Fixture = Join-Path $resolvedWorkspace ($FixturePrefix + [Guid]::NewGuid().ToString('N'))
    Assert-PrivacyFixturePath $false

    $copyArguments = @(
        'copy',
        '--trust',
        '--defaults',
        '-d',
        'project_name=privacy-hook-test',
        '-d',
        'use_sharded_roadmap=false',
        $RepoRoot,
        $Fixture
    )
    $copyResult = Invoke-NativeCapture $Copier.Source $copyArguments $RepoRoot
    Assert-True ($copyResult.Code -eq 0) "Copier failed to render the harness template: $($copyResult.Output)"
    Assert-PrivacyFixturePath $true

    $testHome = Join-Path $Fixture 'test-home'
    $testBin = Join-Path $testHome '.local\bin'
    New-Item -ItemType Directory -Force -Path $testBin | Out-Null
    Copy-Item -LiteralPath $AgentCtl -Destination (Join-Path $testBin 'agent-ctl.exe')
    $env:PATH = "$(Split-Path -Parent $AgentCtl);$OriginalPath"
    $env:HOME = $testHome
    $env:USERPROFILE = $testHome

    $globalConfig = Join-Path $Fixture 'empty-global.gitconfig'
    [IO.File]::WriteAllText($globalConfig, '')
    $env:GIT_CONFIG_GLOBAL = $globalConfig
    $env:GIT_CONFIG_NOSYSTEM = '1'
    Remove-Item Env:\AGENT_APPROVED_GIT_IDENTITIES -ErrorAction SilentlyContinue

    $hookPath = Join-Path $Fixture '.githooks\pre-commit'
    Assert-True (Test-Path -LiteralPath $hookPath -PathType Leaf) 'Copier did not render .githooks/pre-commit.'
    $renderedHook = Get-Content -Raw -LiteralPath $hookPath
    Assert-True ($renderedHook.Contains('${AGENT_APPROVED_GIT_IDENTITIES:-}')) 'Rendered hook is missing the optional approval check.'
    Assert-True ($renderedHook.Contains('--approve-git-identities "$AGENT_APPROVED_GIT_IDENTITIES"')) 'Rendered hook must forward approval as one quoted argument.'

    $emptyGitTemplate = Join-Path $Fixture 'empty-git-template'
    New-Item -ItemType Directory -Path $emptyGitTemplate | Out-Null
    Invoke-CheckedGit @('init', '--quiet', '-b', 'fixture', '--template', $emptyGitTemplate)
    Invoke-CheckedGit @('config', 'user.name', 'Hook Fixture')
    Invoke-CheckedGit @('config', 'user.email', ('hook.fixture' + '@example.invalid'))
    Invoke-CheckedGit @('config', 'core.hooksPath', '.githooks')
    Set-Content -LiteralPath (Join-Path $Fixture 'README.md') -Value 'Safe staged content.' -NoNewline
    Invoke-CheckedGit @('add', 'README.md')

    $localIdentity = Invoke-PreCommitHook $null
    Assert-True ($localIdentity.Code -eq 0) "The hook must accept matching repository-local identity without approval: $($localIdentity.Output)"

    $committerLocal = 'override-committer'
    $emailDomain = '@example.test'
    $committerEmail = $committerLocal + $emailDomain
    $authorEmail = 'override-author' + $emailDomain
    $otherEmail = 'other' + $emailDomain
    $env:GIT_AUTHOR_NAME = 'Override Author'
    $env:GIT_AUTHOR_EMAIL = $authorEmail
    $env:GIT_COMMITTER_NAME = 'Override Committer'
    $env:GIT_COMMITTER_EMAIL = $committerEmail

    $absent = Invoke-PreCommitHook $null
    Assert-True ($absent.Code -ne 0) 'The hook must require approval when the environment overrides the local identity.'
    Assert-True ($absent.Output.Contains('Git author and committer identities require review')) "The no-approval run did not report the identity finding: $($absent.Output)"

    $exactApproval = "Author: Override Author <$authorEmail>; Committer: Override Committer <$committerEmail>"
    $approved = Invoke-PreCommitHook $exactApproval
    Assert-True ($approved.Code -eq 0) "Exact approval was not forwarded as one argument: $($approved.Output)"

    $mismatch = "Author: Other Author <$otherEmail>; Committer: Override Committer <$committerEmail>"
    $mismatched = Invoke-PreCommitHook $mismatch
    Assert-True ($mismatched.Code -ne 0) 'A mismatched approval must not pass the hook.'
    Assert-True ($mismatched.Output.Contains('Git author and committer identities require review')) 'The mismatched run did not report the identity finding.'

    $privateOctets = @('192', '168', '10', '1')
    $privateAddress = $privateOctets -join '.'
    Set-Content -LiteralPath (Join-Path $Fixture 'README.md') -Value "Private address: $privateAddress." -NoNewline
    Invoke-CheckedGit @('add', 'README.md')
    $contentFinding = Invoke-PreCommitHook $exactApproval
    Assert-True ($contentFinding.Code -ne 0) 'Identity approval must not suppress staged content findings.'
    Assert-True ($contentFinding.Output.Contains('private-network address')) 'The approved run did not report the staged content finding.'

    $headCheck = Invoke-NativeCapture $Git.Source @('-C', $Fixture, 'rev-parse', '--verify', 'HEAD') $RepoRoot
    Assert-True ($headCheck.Code -ne 0) 'The isolated hook test must not create a Git commit.'
    Write-Host 'Privacy hook forwarding test passed.'
} catch {
    $testFailure = $_
    throw
} finally {
    $cleanupErrors = @()

    try {
        Remove-PrivacyFixtureSafely
    } catch {
        $cleanupErrors += "Fixture cleanup: $($_.Exception.Message)"
    }

    try {
        Remove-WorkspaceParentSafely
    } catch {
        $cleanupErrors += "Workspace cleanup: $($_.Exception.Message)"
    }

    try {
        Get-ChildItem Env: | Where-Object { $_.Name -like 'GIT_*' } | ForEach-Object {
            Remove-Item -LiteralPath "Env:\$($_.Name)" -ErrorAction SilentlyContinue
        }
        foreach ($name in $OriginalGitEnvironment.Keys) {
            [Environment]::SetEnvironmentVariable($name, $OriginalGitEnvironment[$name], 'Process')
        }
        [Environment]::SetEnvironmentVariable('PATH', $OriginalPath, 'Process')
        [Environment]::SetEnvironmentVariable('HOME', $OriginalHome, 'Process')
        [Environment]::SetEnvironmentVariable('USERPROFILE', $OriginalUserProfile, 'Process')
        [Environment]::SetEnvironmentVariable('AGENT_APPROVED_GIT_IDENTITIES', $OriginalApproval, 'Process')
    } catch {
        $cleanupErrors += "Environment cleanup: $($_.Exception.Message)"
    }

    if ($cleanupErrors.Count -gt 0) {
        $cleanupMessage = "Privacy hook test cleanup failed: $($cleanupErrors -join '; ')"
        if ($null -eq $testFailure) {
            throw $cleanupMessage
        }
        Write-Warning $cleanupMessage
    }
}
