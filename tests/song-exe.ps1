#requires -Version 7.0
# SPEC.md §7 – Fristående song.exe
param([switch]$Play, [string]$Crinkler)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$dir = Join-Path $root "target/song test $([guid]::NewGuid())"
$null = New-Item -ItemType Directory -Path $dir
$asm = Join-Path $dir 'song.asm'
$exe = Join-Path $dir 'song.exe'
$build = Join-Path $root 'tools/build-song.ps1'
& "$root/target/release/synthen.exe" --export-demo $asm
if ($LASTEXITCODE) { throw 'Demo export failed' }
$hash = (Get-FileHash $asm).Hash
& $build $asm -Crinkler $Crinkler
if ((Get-FileHash $asm).Hash -ne $hash) { throw 'Build modified source' }
$binary = (Get-FileHash $exe).Hash
$text = Get-Content -LiteralPath $asm -Raw
if ($Crinkler) {
    # SPEC.md §7 – Fristående song.exe
    foreach ($case in 'failure', 'empty', 'missing') {
        $stub = Join-Path $dir "$case.ps1"
        $body = switch ($case) {
            'failure' { 'exit 1' }
            'missing' { 'exit 0' }
            'empty' { '[IO.File]::WriteAllBytes(($args -like "/OUT:*")[0].Substring(5), [byte[]]@()); exit 0' }
        }
        Set-Content -LiteralPath $stub -Value $body
        $failed = $false
        try { & $build $asm -Crinkler $stub } catch { $failed = $true }
        if (!$failed -or (Get-FileHash $exe).Hash -ne $binary) { throw "Linker $case replaced executable" }
        Remove-Item -LiteralPath $stub
    }
}
Set-Content -LiteralPath $asm -Value '%error intentional failure'
$failed = $false
try { & $build $asm -Crinkler $Crinkler 2>$null } catch { $failed = if ($Crinkler) { $_.Exception.Message -like 'Expected one numeric SAMPLE_RATE*' } else { $_.Exception.Message -eq 'NASM failed' } }
if (!$failed -or (Get-FileHash $exe).Hash -ne $binary) { throw 'Failed build did not preserve executable' }
Remove-Item -LiteralPath $asm
if ($Play) {
    $frames = [double]([regex]::Match($text, '%define SONG_SAMPLES (\d+)').Groups[1].Value)
    $rate = [double]([regex]::Match($text, '%define SAMPLE_RATE (\d+)').Groups[1].Value)
    $duration = $frames / $rate
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $process = Start-Process -FilePath $exe -WorkingDirectory $dir -WindowStyle Hidden -PassThru
    if (!$process.WaitForExit(120000)) { $process.Kill(); throw 'Playback timeout' }
    if ($process.ExitCode -ne 0 -or $watch.Elapsed.TotalSeconds -lt $duration - 0.1) {
        throw 'Playback failed or ended early'
    }
}
Remove-Item -LiteralPath $exe
[IO.Directory]::Delete($dir)
