#requires -Version 7.0
# SPEC.md §75.3 – Verifiering
param([Parameter(Mandatory)][string]$Crinkler)
$ErrorActionPreference = 'Stop'
$linker = (Get-Item -LiteralPath $Crinkler).FullName
$kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/Lib'
$libs = Get-ChildItem -LiteralPath $kits -Directory |
    Sort-Object Name -Descending |
    ForEach-Object { Join-Path $_.FullName 'um/x86' } |
    Where-Object { (Test-Path "$_/kernel32.lib") -and (Test-Path "$_/winmm.lib") -and (Test-Path "$_/user32.lib") } |
    Select-Object -First 1
if (!$libs) { throw 'Install Windows SDK x86 libraries' }
$previous = $env:SYNTHEN_PERCENT_DIR
Push-Location "$PSScriptRoot/.."
try {
    $env:SYNTHEN_PERCENT_DIR = Join-Path $PWD 'target/percent' ([IO.Path]::GetRandomFileName())
    Write-Host "Results in $env:SYNTHEN_PERCENT_DIR"
    Write-Host "Libraries in $libs"
    nasm -v
    cargo test --release --test percent -- --include-ignored
    if ($LASTEXITCODE) { throw 'Percent tests failed' }
    foreach ($case in 'small-base','small-percent','large-base','large-percent') {
        $base = Join-Path $env:SYNTHEN_PERCENT_DIR $case
        nasm -Werror -f win32 -p "$base.asm" tools/play.asm -o "$base.obj"
        if ($LASTEXITCODE) { throw "NASM failed for $case" }
        & $linker /SUBSYSTEM:WINDOWS /ENTRY:play_start /COMPMODE:INSTANT /HASHTRIES:1 /HASHSIZE:4 "/OUT:$base.exe" "$base.obj" "$libs/kernel32.lib" "$libs/winmm.lib" "$libs/user32.lib" > "$base.log"
        if ($LASTEXITCODE) { throw "Crinkler failed for $case" }
        # COFF section sizes include the common WinMM host. Use the object
        # for BSS because the linker's uninitialized total includes padding.
        $obj = [IO.File]::ReadAllBytes("$base.obj")
        $sections = @{}
        $start = 20 + [BitConverter]::ToUInt16($obj, 16)
        for ($i = 0; $i -lt [BitConverter]::ToUInt16($obj, 2); $i++) {
            $at = $start + 40 * $i
            $name = [Text.Encoding]::ASCII.GetString($obj, $at, 8).TrimEnd([char]0)
            $sections[$name] = [BitConverter]::ToUInt32($obj, $at + 16)
        }
        $patch = Select-String -LiteralPath "$base.asm" -Pattern '^; patch-bytes: (\d+)$'
        [pscustomobject]@{
            Case = $case
            Patch = [int]$patch.Matches[0].Groups[1].Value
            Code = $sections['.text']
            Data = $sections['.data']
            BSS = $sections['.bss']
            Exe = (Get-Item -LiteralPath "$base.exe").Length
        }
    }
} finally {
    Pop-Location
    $env:SYNTHEN_PERCENT_DIR = $previous
}
