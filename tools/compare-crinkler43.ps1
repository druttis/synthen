#requires -Version 7.0
param(
    [Parameter(Mandatory)][string]$Asm,
    [Parameter(Mandatory)][string]$Directory,
    [Parameter(Mandatory)][string]$Crinkler
)
$ErrorActionPreference = 'Stop'
# The generator creates a fresh directory, so no old renders can be selected.
cargo run --release --example crinkler43 -- $Asm $Directory
if ($LASTEXITCODE) { throw 'Candidate generation failed' }
$names = 'base','remap','split','grouped','columns'
foreach ($name in $names) {
    $path = Join-Path $Directory "$name.asm"
    $exe = & "$PSScriptRoot/build-song.ps1" -Asm $path -Crinkler $Crinkler
    Write-Host "$name $($exe.Length) B"
}
$best = 'base'
foreach ($name in $names) {
    $path = Join-Path $Directory "$name.asm"
    $pcm = Join-Path $Directory "$name.pcm"
    $time = Measure-Command { & "$PSScriptRoot/render-pcm.ps1" -Asm $path -Output $pcm }
    if ($name -eq 'base') { $reference = $pcm }
    & "$env:SystemRoot/System32/fc.exe" /b $reference $pcm > $null
    if ($LASTEXITCODE -gt 1) { throw 'PCM comparison failed' }
    $same = $LASTEXITCODE -eq 0
    Write-Host "$name $($time.TotalSeconds) s PCM=$same"
    if ($same -and (Get-Item -LiteralPath "$Directory/$name.exe").Length -lt (Get-Item -LiteralPath "$Directory/$best.exe").Length) {
        $best = $name
    }
}
Write-Host "Selected $best"
