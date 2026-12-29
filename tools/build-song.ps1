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
    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/Lib'
    $libs = Get-ChildItem -LiteralPath $kits -Directory |
        Sort-Object Name -Descending |
        ForEach-Object { Join-Path $_.FullName 'um/x86' } |
        Where-Object { (Test-Path "$_/winmm.lib") -and (Test-Path "$_/kernel32.lib") -and (!$Crinkler -or (Test-Path "$_/user32.lib")) } |
        Select-Object -First 1
    if (!$libs) { throw 'Install Windows SDK x86 libraries (kernel32, winmm and user32 for Crinkler)' }
    if ($Crinkler) {
        $flags = '/COMPMODE:INSTANT','/HASHTRIES:1','/HASHSIZE:4'
        $metadata = @(Select-String -LiteralPath $source -CaseSensitive -Pattern '^; synthen-link:')
        if ($metadata.Count) {
            $pattern = '^; synthen-link: (native|code|data|both) (INSTANT 4 0|INSTANT 64 0|FAST 4 0|FAST 48 100|FAST 64 0|FAST 64 100|FAST 64 1000|SLOW 64 0)$'
            if ($metadata.Count -ne 1 -or $metadata[0].Line -cnotmatch $pattern) {
                throw 'Invalid synthen-link metadata'
            }
            $mode, $mb, $order = $Matches[2] -split ' '
            $flags = "/COMPMODE:$mode",'/HASHTRIES:1',"/HASHSIZE:$mb","/ORDERTRIES:$order"
        }
        foreach ($key in 'SAMPLE_RATE','SONG_SAMPLES') {
            $matchesFound = @(Select-String -LiteralPath $source -Pattern "^%define\s+$key\s+([0-9]+)\s*$" -CaseSensitive)
            if ($matchesFound.Count -ne 1) { throw "Expected one numeric $key in exported NASM" }
        }
    }
    & nasm -Werror -f win32 -p $source $player -o "$temp.obj"
    if ($LASTEXITCODE) { throw 'NASM failed' }
    if ($Crinkler) {
        & $Crinkler /SUBSYSTEM:WINDOWS /ENTRY:play_start @flags "/OUT:$temp.exe" "$temp.obj" "$libs/kernel32.lib" "$libs/winmm.lib" "$libs/user32.lib" | Out-Host
        if ($LASTEXITCODE) { throw 'Crinkler failed' }
    } else {
        $libdir = rustc --print target-libdir
        if ($LASTEXITCODE) { throw 'Cannot locate Rust toolchain' }
        $linker = Join-Path (Split-Path $libdir) 'bin/rust-lld.exe'
        & $linker -flavor link /machine:x86 /subsystem:windows /entry:play_start /safeseh:no "/out:$temp.exe" "$temp.obj" "$libs/kernel32.lib" "$libs/winmm.lib"
        if ($LASTEXITCODE) { throw 'Link failed' }
    }
    if (!(Get-Item -LiteralPath "$temp.exe").Length) { throw 'Empty executable' }
    [IO.File]::Move("$temp.exe", $output, $true)
    Get-Item -LiteralPath $output
} finally {
    [IO.File]::Delete("$temp.obj")
    [IO.File]::Delete("$temp.exe")
}
