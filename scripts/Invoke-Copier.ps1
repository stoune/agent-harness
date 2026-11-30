[CmdletBinding(PositionalBinding = $false)]
param(
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$CopierArgs
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if (Get-Command copier -ErrorAction SilentlyContinue) {
    & copier @CopierArgs
    exit $LASTEXITCODE
}

if (Get-Command uvx -ErrorAction SilentlyContinue) {
    & uvx --from copier copier @CopierArgs
    exit $LASTEXITCODE
}

if (Get-Command uv -ErrorAction SilentlyContinue) {
    & uv tool run --from copier copier @CopierArgs
    exit $LASTEXITCODE
}

if (Get-Command docker -ErrorAction SilentlyContinue) {
    $workDir = (Get-Location).Path
    $harnessRoot = Split-Path -Parent $PSScriptRoot
    $mappedArgs = @()
    foreach ($arg in $CopierArgs) {
        if ($arg -eq $harnessRoot) {
            $mappedArgs += '/template'
        } else {
            $mappedArgs += $arg
        }
    }
    & docker run --rm `
        -v "${harnessRoot}:/template:ro" `
        -v "${workDir}:/workspace" `
        -w /workspace `
        ghcr.io/astral-sh/uv:python3.12-bookworm `
        uvx --from copier copier @mappedArgs
    exit $LASTEXITCODE
}

throw 'Neither copier, uv, nor docker was found in PATH.'
