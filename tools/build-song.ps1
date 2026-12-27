#requires -Version 7.0
param([Parameter(Mandatory, Position=0)][string]$Asm, [string]$Crinkler)
$ErrorActionPreference = 'Stop'
$source = (Get-Item -LiteralPath $Asm).FullName
if ([IO.Path]::GetExtension($source) -ne '.asm') { throw 'Expected an exported .asm file' }
$output = [IO.Path]::ChangeExtension($source, '.exe')
$player = if (Select-String -LiteralPath $source -CaseSensitive -Quiet -Pattern '^; synthen-host: small$') {
    "$PSScriptRoot/size20/play-small.asm"
} else {
    "$PSScriptRoot/play.asm"
}
# Build beside the destination so final replacement stays on one volume.
$temp = Join-Path (Split-Path $source) ([IO.Path]::GetRandomFileName())
try {
    if ($Crinkler) {
        $defines = foreach ($key in 'SAMPLE_RATE','SONG_SAMPLES') {
            $matchesFound = @(Select-String -LiteralPath $source -Pattern "^%define\s+$key\s+([0-9]+)\s*$" -CaseSensitive)
            if ($matchesFound.Count -ne 1) { throw "Expected one numeric $key in exported NASM" }
            "-D$key=$($matchesFound[0].Matches[0].Groups[1].Value)"
        }
        & nasm -Werror -f win32 -DSEPARATE_PLAYER @defines $player -o "$temp.obj"
        if ($LASTEXITCODE) { throw 'NASM failed' }
        & "$PSScriptRoot/agm.ps1" $source --goal compressed-size --crinkler $Crinkler --startup "$temp.obj" --entry play_start --candidates 32 --budget 12 -o "$temp.exe"
        if ($LASTEXITCODE) { throw 'AGM or Crinkler failed' }
    } else {
        $libdir = rustc --print target-libdir
        if ($LASTEXITCODE) { throw 'Cannot locate Rust toolchain' }
        $linker = Join-Path (Split-Path $libdir) 'bin/rust-lld.exe'
        $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/Lib'
        $libs = Get-ChildItem -LiteralPath $kits -Directory |
            Sort-Object Name -Descending |
            ForEach-Object { Join-Path $_.FullName 'um/x86' } |
            Where-Object { (Test-Path "$_/winmm.lib") -and (Test-Path "$_/kernel32.lib") } |
            Select-Object -First 1
        if (!$libs) { throw 'Install Windows SDK x86 libraries (kernel32 and winmm)' }
        & nasm -Werror -f win32 -p $source $player -o "$temp.obj"
        if ($LASTEXITCODE) { throw 'NASM failed' }
        & $linker -flavor link /machine:x86 /subsystem:windows /entry:play_start /safeseh:no "/out:$temp.exe" "$temp.obj" "$libs/kernel32.lib" "$libs/winmm.lib"
        if ($LASTEXITCODE) { throw 'Link failed' }
    }
    [IO.File]::Move("$temp.exe", $output, $true)
    Get-Item -LiteralPath $output
} finally {
    [IO.File]::Delete("$temp.obj")
    [IO.File]::Delete("$temp.exe")
}
