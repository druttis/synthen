#requires -Version 7.0
# SPEC.md §13 – Tidig konstantvikning och färre röstplatser
param(
    [Parameter(Mandatory)][string]$Before,
    [Parameter(Mandatory)][string]$After,
    [Parameter(Mandatory)][string]$Crinkler
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$work = Join-Path $root "target/compact-$([guid]::NewGuid())"
$null = New-Item -ItemType Directory -Path $work
Write-Host "Results in $work"
if (!$env:SYNTHEN_DEMO_DIR) { throw 'Set SYNTHEN_DEMO_DIR to the archived demo directory.' }
$dynamic = "$env:SYNTHEN_DEMO_DIR/songs/Shared-Motion.json"
$fixed = Get-Content -LiteralPath $dynamic -Raw | ConvertFrom-Json
# Keep the string model and score unchanged. A second lane doubles the first
# lane's output. Only the positive modulation branch is ever reached.
$fixed.project.patches += @{ name = 'Scale' }
$fixed.project.globals += 3
$fixed.instruments[2] = @{
    nodes = @(@{unit='Code'; x=48; y=56; values=@(); source='globalout amount; amount=0.25;'})
    wires = @()
}
$fixed.instruments += @{
    nodes = @(@{unit='Code'; x=48; y=56; values=@(); source='globalin amount; globalout vibrato; vibrato=amount*2;'})
    wires = @()
}
$strings = $fixed.instruments[0]
$strings.nodes += @{
    unit='Code'; x=343; y=408; values=@(0.5)
    source='modin depth; out value; float ring[257]; if depth > 0 { value=depth; } else { ring[0]=random(); value=ring[0]; }'
}
$wire = @($strings.wires | Where-Object { $_.from -eq 4 -and $_.to -eq 2 -and $_.input -eq 4 })
if ($wire.Count -ne 1 -or $strings.nodes.Count -ne 6 -or $strings.nodes[4].unit -ne 'GlobalInput') {
    throw 'Shared Motion no longer has the expected modulation path'
}
$wire[0].from = 5
$strings.wires += @{from=4; to=5; input=0; output=0}
ConvertTo-Json -InputObject $fixed -Depth 64 | Set-Content -LiteralPath "$work/fixed.json" -Encoding utf8NoBOM
$results = foreach ($case in 'fixed','dynamic') {
    $song = if ($case -eq 'fixed') { "$work/fixed.json" } else { $dynamic }
    foreach ($version in 'before','after') {
        $exporter = if ($version -eq 'before') { $Before } else { $After }
        $dir = "$work/$case-$version"
        & $exporter --export-variants $song $dir *> "$dir.log"
        if ($LASTEXITCODE) { throw "Export failed. See $dir.log" }
        $asm = "$dir/compact.asm"
        & "$PSScriptRoot/build-song.ps1" -Asm $asm -Crinkler $Crinkler *> "$dir/pack.log"
        $words = Select-String -LiteralPath $asm -Pattern '^%define VOICE_WORDS (\d+)'
        [pscustomobject]@{
            Case = $case
            Version = $version
            VoiceWords = [int]$words.Matches[0].Groups[1].Value
            # NASM templates can have different checkout line endings.
            AsmBytesLF = [Text.Encoding]::UTF8.GetByteCount([IO.File]::ReadAllText($asm).ReplaceLineEndings("`n"))
            ExeBytes = (Get-Item -LiteralPath "$dir/compact.exe").Length
        }
    }
}
$results | Export-Csv -LiteralPath "$work/results.csv"
$results
