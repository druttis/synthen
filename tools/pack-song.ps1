#requires -Version 7.0
param(
    [Parameter(Mandatory)][string]$Song,
    [Parameter(Mandatory)][string]$Output,
    [Parameter(Mandatory)][string]$Crinkler,
    [switch]$ExtendedPrecision,
    [switch]$OptimizeCalls,
    [switch]$Outline,
    [string]$Exporter
)
$ErrorActionPreference = 'Stop'
$exporter = if ($Exporter) {
    (Get-Item -LiteralPath $Exporter).FullName
} else {
    Join-Path (Split-Path $PSScriptRoot) 'target/release/synthen.exe'
}
$songPath = (Get-Item -LiteralPath $Song).FullName
$linker = (Get-Item -LiteralPath $Crinkler).FullName
$exe = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
if ([IO.Path]::GetExtension($exe) -ne '.exe') { throw 'Expected an .exe output path' }
$asm = [IO.Path]::ChangeExtension($exe, '.asm')
if ($exe -in $exporter, $linker, $songPath -or $asm -eq $songPath) { throw 'Output would overwrite an input' }
if ([IO.Directory]::Exists($exe) -or [IO.Directory]::Exists($asm)) { throw 'Expected output files' }

# Keep both existing outputs untouched until all candidates have been built.
$parent = [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($exe))
$stage = Join-Path $parent.FullName "pack-$([guid]::NewGuid())"
$null = New-Item -ItemType Directory -Path $stage
try {
    $options = @()
    if ($Outline) { $options += '--outline' }
    $options += '--byte-pool'
    if ($ExtendedPrecision) { $options += '--extended' }
    & $exporter --export-variants $songPath $stage @options
    if ($LASTEXITCODE) { throw 'Variant export failed' }

    $best = $null
    $players = @()
    $strategies = 'specialized', 'shared', 'hybrid', 'compact'
    if ([IO.File]::Exists("$stage/compact-original.asm")) {
        $strategies += 'compact-original'
    }
    if ($Outline) {
        # The exporter omits unsuccessful or duplicate matches. Append any
        # extra candidates after all ordinary ones so ties keep the baseline.
        $extra = foreach ($base in $strategies) {
            foreach ($kind in 'outline', 'param') {
                if ([IO.File]::Exists("$stage/$base-$kind.asm")) { "$base-$kind" }
            }
        }
        if ($extra) { $strategies += $extra }
    }
    # Include byte pools last, even after outlining. The whole linked file
    # must beat every alternative that keeps its original float pool.
    $pools = foreach ($base in $strategies) {
        foreach ($kind in 'byte', 'bss-byte') {
            if ([IO.File]::Exists("$stage/$base-$kind.asm")) { "$base-$kind" }
        }
    }
    if ($pools) { $strategies += $pools }
    foreach ($strategy in $strategies) {
        $source = Join-Path $stage "$strategy.asm"
        & "$PSScriptRoot/build-song.ps1" -Asm $source -Crinkler $linker | Out-Host
        $candidate = Get-Item -LiteralPath (Join-Path $stage "$strategy.exe")
        if (!$candidate.Length) { throw "Empty executable for $strategy" }
        Write-Host "$strategy $($candidate.Length) bytes"
        $players += $candidate
        # A tie keeps the earlier strategy.
        if (!$best -or $candidate.Length -lt $best.Length) { $best = $candidate }
    }

    if ($OptimizeCalls) {
        Write-Host 'Inlining search is not exhaustive. Testing individual routines, then combining measured improvements.'
        . "$PSScriptRoot/inline-search.ps1"
        . "$PSScriptRoot/inline-asm.ps1"
        $inline = Find-SynthenInlinePlayer $stage $linker $players
        # Preserve the same precedence across the inlining and baseline
        # searches. Within a class a tie keeps the non-inlined file.
        function Get-SynthenVariantRank([string]$Name) {
            $base = ($Name -split '-(inline|combined)-')[0]
            2 * [int]($base -match '-byte$') + [int]($base -match '-(outline|param)(-|$)')
        }
        if ($inline.Length -lt $best.Length -or
            ($inline.Length -eq $best.Length -and
             (Get-SynthenVariantRank $inline.BaseName) -lt (Get-SynthenVariantRank $best.BaseName))) {
            $best = $inline
        }
    }

    # The previous executable may still be playing. Roll back the source
    # if Windows refuses to replace that executable.
    $winner = [IO.Path]::ChangeExtension($best.FullName, '.asm')
    $backup = "$stage.previous.asm"
    if ([IO.File]::Exists($asm)) {
        [IO.File]::Replace($winner, $asm, $backup)
    } else {
        [IO.File]::Move($winner, $asm)
    }
    try {
        [IO.File]::Move($best.FullName, $exe, $true)
    } catch {
        if ([IO.File]::Exists($backup)) {
            [IO.File]::Move($backup, $asm, $true)
        } else {
            [IO.File]::Delete($asm)
        }
        throw
    }
    [IO.File]::Delete($backup)
    Write-Host "Selected $($best.BaseName) ($($best.Length) bytes)"
    Get-Item -LiteralPath $exe, $asm
} finally {
    Remove-Item -LiteralPath $stage -Recurse -Force
}
