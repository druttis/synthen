#requires -Version 7.0
param(
    [Parameter(Mandatory)][string]$Song,
    [Parameter(Mandatory)][string]$Output,
    [Parameter(Mandatory)][string]$Crinkler,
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

# Use the same candidate selection, PCM checks and atomic publication as F6.
$options = @('--crinkler', $linker, '--size-budget', "$SizeBudget")
if ($OptimizeCalls) { $options += '--optimize-calls' }
if ($Outline) { $options += '--outline' }
& $exporter --pack-exe $songPath $exe @options | Out-Host
if ($LASTEXITCODE) { throw 'Song packing failed' }
Get-Item -LiteralPath $exe, $asm
