#requires -Version 7.0
# SPEC.md §14 – DSP-patternmatchning och automatisk outlining
param(
    [Parameter(Mandatory)][string]$Song,
    [Parameter(Mandatory)][string]$Crinkler,
    [ValidateRange(3,99)][int]$Runs = 5,
    [switch]$ExtendedPrecision,
    [string]$Exporter
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$work = Join-Path $root "target/outline-$([guid]::NewGuid())"
$null = New-Item -ItemType Directory -Path $work
$lld = Join-Path (Split-Path (rustc --print target-libdir)) 'bin/rust-lld.exe'
$kernel = (Get-Item "${env:ProgramFiles(x86)}/Windows Kits/10/Lib/*/um/x86/kernel32.lib" |
    Sort-Object FullName | Select-Object -Last 1).FullName
Write-Host "Results in $work"
$options = @('--outline')
if ($ExtendedPrecision) { $options += '--extended' }
if (!$Exporter) { $Exporter = "$root/target/release/synthen.exe" }
& $Exporter --export-variants $Song $work @options
if ($LASTEXITCODE) { throw 'Export failed' }

function Measure-OutlinePlayer([IO.FileInfo]$Asm) {
    $base = Join-Path $work $Asm.BaseName
    $frames = [int](Select-String -LiteralPath $Asm.FullName -Pattern '^%define SONG_SAMPLES (\d+)$').Matches[0].Groups[1].Value
    & nasm -Werror -f win32 "-DBENCH_RUNS=$Runs" -p $Asm.FullName "$root/tests/support/render.asm" -o "$base.obj"
    if ($LASTEXITCODE) { throw 'NASM failed' }
    & $lld -flavor link /machine:x86 /subsystem:console /entry:test_start /safeseh:no "/out:$base-test.exe" "$base.obj" $kernel
    if ($LASTEXITCODE) { throw 'Link failed' }
    $info = [Diagnostics.ProcessStartInfo]::new("$base-test.exe")
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $file = [IO.File]::Create("$base.bin")
    try {
        $process = [Diagnostics.Process]::Start($info)
        try {
            $copy = $process.StandardOutput.BaseStream.CopyToAsync($file)
            if (!$process.WaitForExit(120000 * ($Runs+2))) {
                $process.Kill()
                throw 'Render timed out'
            }
            $null = $copy.GetAwaiter().GetResult()
            if ($process.ExitCode -or $file.Length -ne 8L * ($frames+$Runs+2)) {
                throw "Render failed for $base ($($process.ExitCode))"
            }
        } finally { $process.Dispose() }
        $file.Position = 0
        $reader = [IO.BinaryReader]::new($file)
        $hz = $reader.ReadInt64()
        $last = $reader.ReadInt64()
        $times = for ($i=0; $i -lt $Runs; ++$i) {
            $now = $reader.ReadInt64()
            1000.0 * ($now-$last) / $hz
            $last = $now
        }
        $hash = (Get-FileHash -InputStream $file -Algorithm SHA256).Hash
    } finally { $file.Dispose() }
    $sorted = @($times | Sort-Object)
    $median = ($sorted[($Runs-1) -shr 1] + $sorted[$Runs -shr 1]) / 2
    & "$PSScriptRoot/build-song.ps1" -Asm $Asm.FullName -Crinkler $Crinkler *> "$base.log"
    [pscustomobject]@{
        Variant = $Asm.BaseName
        Frames = $frames
        Calls = @(Select-String -LiteralPath $Asm.FullName -Pattern '^ +call (outline|stream)_\d+$').Count
        ExeBytes = (Get-Item -LiteralPath "$base.exe").Length
        MedianMs = [math]::Round($median,3)
        TimesMs = $times -join ' '
        SHA256 = $hash
    }
}

# Measure each distinct outlined source against the matching base.
$files = @(Get-ChildItem -LiteralPath $work -Filter '*.asm')
$results = foreach ($asm in $files | Where-Object BaseName -NotMatch '-(outline|param|stream)$') {
    $variants = @($files | Where-Object BaseName -In @("$($asm.BaseName)-outline","$($asm.BaseName)-param","$($asm.BaseName)-stream"))
    if (!$variants.Count -and $asm.BaseName -ne 'specialized') { continue }
    $reference = Measure-OutlinePlayer $asm
    $reference
    foreach ($candidate in $variants) {
        $trial = Measure-OutlinePlayer $candidate
        if ($trial.SHA256 -ne $reference.SHA256) { throw "Audio changed for $candidate" }
        $trial
    }
}
$results | Export-Csv -LiteralPath "$work/results.csv"
$results | Format-Table Variant, Frames, Calls, ExeBytes, MedianMs
