#requires -Version 7.0
# SPEC.md §7 – Jämförelse av packade nodrutiner
param([string]$Crinkler)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$pack = Join-Path $root 'tools/pack-song.ps1'
$song = Join-Path $root 'demos/songs/song.json'
$dir = Join-Path $root "target/pack test $([guid]::NewGuid())"
$null = New-Item -ItemType Directory -Path $dir
$exe = Join-Path $dir 'winning song.exe'
$asm = [IO.Path]::ChangeExtension($exe, '.asm')
try {
    # Control export and link results independently of installed tools.
    # These aliases live only inside the test block.
    & {
        function Export-TestVariants($flag, $inputSong, $stage) {
            if ($flag -ne '--export-variants' -or $inputSong -ne $song) { throw 'Unexpected export arguments' }
            if ($failure -eq 'export') {
                $global:LASTEXITCODE = 1
                return
            }
            foreach ($variant in 'specialized', 'shared', 'hybrid') {
                [IO.File]::WriteAllText("$stage/$variant.asm", $variant)
            }
            $global:LASTEXITCODE = 0
        }
        function Build-TestVariant($Asm, $Crinkler) {
            if ($Crinkler -ne $pack) { throw 'Unexpected linker' }
            $name = [IO.File]::ReadAllText($Asm)
            if ($failure -eq $name) { throw 'Test failure' }
            $builds.Add($name)
            [IO.File]::WriteAllText([IO.Path]::ChangeExtension($Asm, '.exe'), $name.PadRight($sizes[$name]))
        }
        Set-Alias -Name (Join-Path $root 'target/release/synthen.exe') -Value Export-TestVariants
        Set-Alias -Name "$(Split-Path $pack)/build-song.ps1" -Value Build-TestVariant
        $sizes = @{ specialized = 30; shared = 30; hybrid = 30 }
        $failure = ''
        foreach ($expected in 'specialized', 'shared', 'hybrid') {
            $builds = [Collections.Generic.List[string]]::new()
            & $pack -Song $song -Output $exe -Crinkler $pack | Out-Null
            if (($builds -join ',') -ne 'specialized,shared,hybrid' -or
                [IO.File]::ReadAllText($asm) -ne $expected -or
                [IO.File]::ReadAllText($exe) -ne $expected.PadRight($sizes[$expected])) {
                throw "Incorrect winner, expected $expected"
            }
            $sizes[$expected] = 40
        }
        foreach ($failure in 'export', 'hybrid') {
            try {
                & $pack -Song $song -Output $exe -Crinkler $pack | Out-Null
                throw 'Expected failure'
            } catch {
                $reason = if ($failure -eq 'export') { 'Variant export failed' } else { 'Test failure' }
                if ($_.Exception.Message -ne $reason) { throw }
            }
            if ([IO.File]::ReadAllText($asm) -ne 'hybrid' -or
                [IO.File]::ReadAllText($exe) -ne 'hybrid'.PadRight(30)) {
                throw 'Failed run changed previous output'
            }
        }
        if ($IsWindows) {
            $failure = ''
            $sizes.specialized = 1
            $lock = [IO.File]::OpenRead($exe)
            $blocked = $false
            try {
                & $pack -Song $song -Output $exe -Crinkler $pack | Out-Null
            } catch {
                $blocked = $true
            } finally {
                $lock.Dispose()
            }
            if (!$blocked -or [IO.File]::ReadAllText($asm) -ne 'hybrid' -or
                [IO.File]::ReadAllText($exe) -ne 'hybrid'.PadRight(30)) {
                throw 'Locked executable left mismatched files'
            }
        }
    }
    if ($Crinkler) {
        & $pack -Song $song -Output $exe -Crinkler $Crinkler
        $header = [IO.File]::ReadAllBytes($exe)
        if ($header[0] -ne 0x4d -or $header[1] -ne 0x5a -or
            !(Select-String -LiteralPath $asm -Pattern '^%define SONG_SAMPLES ' -Quiet)) {
            throw 'Missing packed player or Synthen source'
        }
    }
} finally {
    Remove-Item -LiteralPath $dir -Recurse -Force
}
