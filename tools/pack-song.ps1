#requires -Version 7.0
param(
    [Parameter(Mandatory)][string]$Song,
    [Parameter(Mandatory)][string]$Output,
    [Parameter(Mandatory)][string]$Crinkler,
    [switch]$ExtendedPrecision,
    [switch]$OptimizeCalls,
    [switch]$Outline,
    [string]$Exporter,
    [ValidateRange(0, 1000)][int]$SizeBudget = 0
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

# Compare every byte, including signed zero and NaN payloads, with bounded memory.
function Test-SynthenPcm([string]$Reference, [string]$Candidate) {
    $a = [IO.BinaryReader]::new([IO.File]::OpenRead($Reference))
    try {
        $b = [IO.BinaryReader]::new([IO.File]::OpenRead($Candidate))
        try {
            if (!$a.BaseStream.Length -or $a.BaseStream.Length -ne $b.BaseStream.Length) { return $false }
            while ($a.BaseStream.Position -lt $a.BaseStream.Length) {
                if (![Linq.Enumerable]::SequenceEqual($a.ReadBytes(1MB), $b.ReadBytes(1MB))) { return $false }
            }
            return $true
        } finally { $b.Dispose() }
    } finally { $a.Dispose() }
}

# Keep the float pool and outlining priorities before breaking ties by opcode
# order. Within each rank the existing strategy order remains stable.
function Get-SynthenVariantRank([string]$Name) {
    $base = ($Name -split '-(inline|combined)-')[0]
    $order = if ($base -match '-reverse$') { 2 } elseif ($base -match '-frequency$') { 1 } else { 0 }
    $base = $base -replace '-(frequency|reverse)$', ''
    6 * [int]($base -match '-byte$') + 3 * [int]($base -match '-(outline|param|stream)(-|$)') + $order
}

# Keep both existing outputs untouched until all candidates have been built.
$parent = [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($exe))
$stage = Join-Path $parent.FullName "pack-$([guid]::NewGuid())"
$null = New-Item -ItemType Directory -Path $stage
try {
    $options = @()
    if ($Outline) { $options += '--outline' }
    $options += '--byte-pool'
    if ($ExtendedPrecision) { $options += '--extended' }
    $options += '--opcode-orders'
    & $exporter --export-variants $songPath $stage @options
    if ($LASTEXITCODE) { throw 'Variant export failed' }

    $best = $null
    $players = @()
    $strategies = 'specialized', 'shared', 'hybrid', 'compact'
    if ([IO.File]::Exists("$stage/compact-original.asm")) {
        $strategies += 'compact-original'
    }
    # Project Code can request call candidates even without -Outline.
    # The stage is fresh, so only consider files from this export.
    $extra = foreach ($base in $strategies) {
        foreach ($kind in 'outline', 'param') {
            if ([IO.File]::Exists("$stage/$base-$kind.asm")) { "$base-$kind" }
        }
    }
    if ($extra) { $strategies += $extra }
    # Include byte pools last, even after outlining. The whole linked file
    # must beat every alternative that keeps its original float pool.
    $pools = foreach ($base in $strategies) {
        foreach ($kind in 'byte', 'bss-byte') {
            if ([IO.File]::Exists("$stage/$base-$kind.asm")) { "$base-$kind" }
        }
    }
    if ($pools) { $strategies += $pools }
    foreach ($strategy in $strategies) {
        $reference = "$stage/$strategy.pcm"
        foreach ($suffix in '', '-frequency', '-reverse') {
            $name = "$strategy$suffix"
            $source = "$stage/$name.asm"
            $histogram = Select-String -LiteralPath $source -Pattern '^; opcode-histogram: (.+)$'
            $size = Select-String -LiteralPath $source -Pattern '^; patch-bytes: (\d+)$'
            if (!$histogram -or !$size) { throw "Missing opcode statistics in $source" }
            & "$PSScriptRoot/build-song.ps1" -Asm $source -Crinkler $linker | Out-Host
            $candidate = Get-Item -LiteralPath "$stage/$name.exe"
            if (!$candidate.Length) { throw "Empty executable for $name" }
            $pcm = "$stage/$name.pcm"
            & "$PSScriptRoot/render-pcm.ps1" -Asm $source -Output $pcm
            if (!$suffix) {
                $referenceBytes = $candidate.Length
                $status = 'reference'
            } else {
                $status = if (Test-SynthenPcm $reference $pcm) { 'identical' } else { 'mismatch' }
                [IO.File]::Delete($pcm)
            }
            $delta = $candidate.Length - $referenceBytes
            Write-Host "$name $($candidate.Length) bytes delta=$delta PCM=$status $($size.Line) $($histogram.Line)"
            if ($status -eq 'mismatch') { continue }
            $players += $candidate
            if (!$best -or $candidate.Length -lt $best.Length -or
                ($candidate.Length -eq $best.Length -and
                 (Get-SynthenVariantRank $name) -lt (Get-SynthenVariantRank $best.BaseName))) {
                $best = $candidate
            }
        }
        if (!$OptimizeCalls) { [IO.File]::Delete($reference) }
    }

    if ($OptimizeCalls) {
        Write-Host 'Inlining search is not exhaustive. Testing individual routines, then combining measured improvements.'
        . "$PSScriptRoot/inline-search.ps1"
        . "$PSScriptRoot/inline-asm.ps1"
        $players = $players | Sort-Object -Stable { Get-SynthenVariantRank $_.BaseName }
        $inline = Find-SynthenInlinePlayer $stage $linker $players -Verify {
            param($BaseName, $Trial)
            $strategy = $BaseName -replace '-(frequency|reverse)$', ''
            $pcm = "$stage/trial.pcm"
            & "$PSScriptRoot/render-pcm.ps1" -Asm ([IO.Path]::ChangeExtension($Trial.FullName, '.asm')) -Output $pcm
            $verified = Test-SynthenPcm "$stage/$strategy.pcm" $pcm
            [IO.File]::Delete($pcm)
            if (!$verified) { Write-Host "$($Trial.BaseName) PCM=mismatch" }
            $verified
        }
        # Preserve the same precedence across the inlining and baseline
        # searches. Within a class a tie keeps the non-inlined file.
        if ($inline.Length -lt $best.Length -or
            ($inline.Length -eq $best.Length -and
             (Get-SynthenVariantRank $inline.BaseName) -lt (Get-SynthenVariantRank $best.BaseName))) {
            $best = $inline
        }
    }

    if ($SizeBudget) {
        # Compare with the actual winner, including any previous inlining.
        $source = [IO.Path]::ChangeExtension($best.FullName, '.asm')
        $trials = Join-Path $stage 'size'
        & $exporter --size-variants $source $trials
        if ($LASTEXITCODE) { throw 'Size candidate export failed' }
        $reference = Join-Path $trials 'reference.pcm'
        & "$PSScriptRoot/render-pcm.ps1" -Asm $source -Output $reference
        $baseline = $best.Length
        foreach ($trial in Get-ChildItem -LiteralPath $trials -Filter '*.asm' -File |
                Sort-Object Name | Select-Object -First $SizeBudget) {
            $pcm = [IO.Path]::ChangeExtension($trial.FullName, '.pcm')
            try {
                & "$PSScriptRoot/render-pcm.ps1" -Asm $trial.FullName -Output $pcm
                if (!(Test-SynthenPcm $reference $pcm)) {
                    Write-Warning "$($trial.Name) PCM=mismatch"
                    continue
                }
                & "$PSScriptRoot/build-song.ps1" -Asm $trial.FullName -Crinkler $linker | Out-Host
                $candidate = Get-Item -LiteralPath ([IO.Path]::ChangeExtension($trial.FullName, '.exe'))
                if (!$candidate.Length) { throw 'Empty trial executable' }
                Write-Host "$($trial.Name) $($candidate.Length) bytes delta=$($candidate.Length - $baseline) PCM=identical"
                if ($candidate.Length -lt $best.Length) { $best = $candidate }
            } catch {
                Write-Warning "$($trial.Name) skipped. $_"
            } finally {
                [IO.File]::Delete($pcm)
            }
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
