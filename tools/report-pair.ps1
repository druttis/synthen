#requires -Version 5.1
# Rebuild a trusted Synthen winner and a local USE_SECTIONS 4klang export.
param(
    [Parameter(Mandatory)][string]$Asm,
    [Parameter(Mandatory)][string]$Original,
    [Parameter(Mandatory)][string]$Crinkler,
    [Parameter(Mandatory)][string]$Directory
)
$ErrorActionPreference = 'Stop'
$linker = (Get-Item -LiteralPath $Crinkler).FullName
$kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/Lib'
$libs = Get-ChildItem -LiteralPath $kits -Directory | Sort-Object Name -Descending |
    ForEach-Object { Join-Path $_.FullName 'um/x86' } |
    Where-Object { (Test-Path "$_/kernel32.lib") -and (Test-Path "$_/winmm.lib") -and (Test-Path "$_/user32.lib") } |
    Select-Object -First 1
if (!$libs) { throw 'Windows SDK x86 libraries required' }
if (!(Select-String -LiteralPath $Asm -Pattern '^; synthen-link: data FAST 64 1000$' -Quiet)) {
    throw 'Expected the data FAST 64 1000 winner'
}
$work = New-Item -ItemType Directory -Path $Directory
Copy-Item -LiteralPath $Asm -Destination "$work/synthen.asm"
foreach ($file in '4klang.asm','4klang.inc') {
    Copy-Item -LiteralPath (Join-Path $Original $file) -Destination $work.FullName
}
Push-Location -LiteralPath $work.FullName
try {
    @'
%include "4klang.asm"
%define SONG_SAMPLES MAX_SAMPLES
section .text
_synthen_render:
    push dword [esp+4]
    call __4klang_render@4
    ret
'@ | Set-Content -LiteralPath original.asm -Encoding ascii
    nasm -v
    Write-Output $libs
    foreach ($name in 'synthen','original') {
        # Original NASM uses labels without colons in both ASM and INC.
        nasm -Werror -w-label-orphan -f win32 -p "$name.asm" "$PSScriptRoot/play.asm" -o "$name.obj"
        if ($LASTEXITCODE) { throw "NASM failed for $name" }
        & $linker /SUBSYSTEM:WINDOWS /ENTRY:play_start /COMPMODE:FAST /HASHTRIES:1 /HASHSIZE:64 /ORDERTRIES:1000 `
            "/REPORT:$name.html" "/OUT:$name.exe" "$name.obj" "$libs/kernel32.lib" "$libs/winmm.lib" "$libs/user32.lib" *> "$name.log"
        if ($LASTEXITCODE) { throw "Crinkler failed for $name. See $name.log" }
        $bytes = (Get-Item -LiteralPath "$name.exe").Length
        $hash = (Get-FileHash -LiteralPath "$name.exe").Hash
        Write-Output "$name $bytes $hash"
    }
} finally {
    Pop-Location
}
