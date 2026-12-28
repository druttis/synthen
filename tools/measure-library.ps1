#requires -Version 7.0
# SPEC.md §10 – Kompilering och verifiering
param([Parameter(Mandatory)][string]$Crinkler)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$linker = (Get-Item -LiteralPath $Crinkler).FullName
& cargo build --manifest-path "$root/Cargo.toml" --release --locked --target-dir "$root/target"
if ($LASTEXITCODE) { throw 'Release build failed' }
$work = Join-Path $root "target/library-$([guid]::NewGuid())"
$null = New-Item -ItemType Directory -Path $work
$exporter = Join-Path $work 'synthen.exe'
Copy-Item -LiteralPath "$root/target/release/synthen.exe" -Destination $exporter
Write-Host "Results in $work"

function Measure-SynthenSong([string]$Name, [string]$Song) {
    $asm = Join-Path $work "$Name.asm"
    & $exporter --export-asm $Song $asm *> "$work/$Name-export.log"
    if ($LASTEXITCODE) { throw "Export failed for $Name. See $work/$Name-export.log" }
    & "$PSScriptRoot/build-song.ps1" -Asm $asm -Crinkler $linker *> "$work/$Name-pack.log"
    if ($LASTEXITCODE) { throw "Packing failed for $Name. See $work/$Name-pack.log" }
    $result = [pscustomobject]@{
        Name = $Name
        AsmBytes = (Get-Item -LiteralPath $asm).Length
        ExeBytes = (Get-Item -LiteralPath "$work/$Name.exe").Length
        AsmSHA256 = (Get-FileHash -LiteralPath $asm).Hash
    }
    $result | Export-Csv -LiteralPath "$work/sizes.csv" -Append
    Write-Host "$Name $($result.ExeBytes) bytes"
}

function Measure-SynthenVariant([string]$Name, $Document) {
    $path = Join-Path $work "$Name.json"
    ConvertTo-Json -InputObject $Document -Depth 64 | Set-Content -LiteralPath $path -Encoding utf8NoBOM
    Measure-SynthenSong $Name $path
}

if (!$env:SYNTHEN_DEMO_DIR) { throw 'Set SYNTHEN_DEMO_DIR to the archived demo directory.' }
$demos = $env:SYNTHEN_DEMO_DIR
Measure-SynthenSong 'original' "$demos/songs/song.json"
$demo = Get-Content -LiteralPath "$demos/songs/song.json" -Raw | ConvertFrom-Json
$demo.instruments[0] = (Get-Content -LiteralPath "$demos/Shared-Pulse.json" -Raw | ConvertFrom-Json).patch
$clock = @($demo.instruments[0].nodes | Where-Object global)
if ($clock.Count -ne 1) { throw 'Expected one global oscillator' }
$clock[0].global = $false
Measure-SynthenVariant 'pulse-voice' $demo
$clock[0].global = $true
Measure-SynthenVariant 'pulse-global' $demo

$board = Get-Content -LiteralPath "$demos/songs/Soundboard.json" -Raw | ConvertFrom-Json
$strings = $board.instruments[0]
foreach ($unit in 'LastFx', 'LastVoice') {
    $ids = @(for ($i = 0; $i -lt $strings.nodes.Count; $i++) {
        if ($strings.nodes[$i].unit -eq $unit) { $i }
    })
    if ($ids.Count -ne 1) { throw "Expected one $unit reader" }
    $strings.wires = @($strings.wires | Where-Object from -NE $ids[0])
    $variant = if ($unit -eq 'LastFx') { 'string' } else { 'excitation' }
    Measure-SynthenVariant $variant $board
}
Measure-SynthenSong 'soundboard' "$demos/songs/Soundboard.json"

# Same notes, routing and instruments, with only the lane processors bypassed.
$relay = Get-Content -LiteralPath "$demos/songs/Relay-Room.json" -Raw | ConvertFrom-Json
foreach ($lane in $relay.project.lanes) { $lane.patch = $null }
Measure-SynthenVariant 'relay-dry' $relay
Measure-SynthenSong 'relay' "$demos/songs/Relay-Room.json"
