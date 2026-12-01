# SPDX-License-Identifier: MIT

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$repoRoot = Split-Path -Parent $PSScriptRoot
$fixture = Join-Path ([System.IO.Path]::GetTempPath()) "agent-harness-ui-bench-$([guid]::NewGuid().ToString('N'))"

try {
    $scriptDir = Join-Path $fixture 'scripts'
    $htmlDir = Join-Path $fixture 'docs\ui-bench'
    New-Item -ItemType Directory -Path $scriptDir, $htmlDir -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $repoRoot 'template\scripts\{% if has_ui %}New-UiAcceptanceBench.ps1{% endif %}') -Destination (Join-Path $scriptDir 'New-UiAcceptanceBench.ps1')
    Copy-Item -LiteralPath (Join-Path $repoRoot 'template\{% if has_ui %}docs{% endif %}\ui-bench\onion-skin-template.html') -Destination $htmlDir

    $image = Join-Path $fixture 'synthetic.png'
    $output = Join-Path $fixture 'bench.html'
    $png = [Convert]::FromBase64String('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a0y8AAAAASUVORK5CYII=')
    [System.IO.File]::WriteAllBytes($image, $png)
    $title = 'Review </script><script>alert(1)</script>'

    & (Join-Path $scriptDir 'New-UiAcceptanceBench.ps1') -Reference $image -Candidate $image -Output $output -Title $title
    $html = Get-Content -LiteralPath $output -Raw -Encoding UTF8
    if ([regex]::Matches($html, '(?i)</script\s*>').Count -ne 1) {
        throw 'A title must not create additional script elements.'
    }
    $match = [regex]::Match($html, '(?m)^\s+title: (.+),\s*$')
    if (-not $match.Success -or (ConvertFrom-Json -InputObject $match.Groups[1].Value) -cne $title) {
        throw 'The generated JavaScript title must preserve the supplied text.'
    }
    if ([regex]::Matches($html, 'data:image/png;base64,').Count -ne 2) {
        throw 'The bench must embed both local images.'
    }
    Write-Host 'UI acceptance bench template regression checks passed.'
} finally {
    if (Test-Path -LiteralPath $fixture) {
        $resolvedFixture = (Resolve-Path -LiteralPath $fixture).ProviderPath
        $tempRoot = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath()).TrimEnd('\')
        $fixtureItem = Get-Item -LiteralPath $resolvedFixture -Force
        if ((Split-Path -Parent $resolvedFixture) -ne $tempRoot -or
            -not (Split-Path -Leaf $resolvedFixture).StartsWith('agent-harness-ui-bench-') -or
            ($fixtureItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw 'Refusing to remove an unexpected UI bench fixture path.'
        }
        Remove-Item -LiteralPath $resolvedFixture -Recurse -Force
    }
}
