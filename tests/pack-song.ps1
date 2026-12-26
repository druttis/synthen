#requires -Version 7.0
# SPEC.md §12 – Exportoptimering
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
            foreach ($variant in 'specialized', 'shared', 'hybrid', 'compact') {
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
        $sizes = @{ specialized = 30; shared = 30; hybrid = 30; compact = 30 }
        $failure = ''
        foreach ($expected in 'specialized', 'shared', 'hybrid', 'compact') {
            $builds = [Collections.Generic.List[string]]::new()
            & $pack -Song $song -Output $exe -Crinkler $pack | Out-Null
            if (($builds -join ',') -ne 'specialized,shared,hybrid,compact' -or
                [IO.File]::ReadAllText($asm) -ne $expected -or
                [IO.File]::ReadAllText($exe) -ne $expected.PadRight($sizes[$expected])) {
                throw "Incorrect winner, expected $expected"
            }
            $sizes[$expected] = 40
        }
        foreach ($failure in 'export', 'hybrid', 'compact') {
            try {
                & $pack -Song $song -Output $exe -Crinkler $pack | Out-Null
                throw 'Expected failure'
            } catch {
                $reason = if ($failure -eq 'export') { 'Variant export failed' } else { 'Test failure' }
                if ($_.Exception.Message -ne $reason) { throw }
            }
            if ([IO.File]::ReadAllText($asm) -ne 'compact' -or
                [IO.File]::ReadAllText($exe) -ne 'compact'.PadRight(30)) {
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
            if (!$blocked -or [IO.File]::ReadAllText($asm) -ne 'compact' -or
                [IO.File]::ReadAllText($exe) -ne 'compact'.PadRight(30)) {
                throw 'Locked executable left mismatched files'
            }
        }
    }
    # SPEC.md §12 – Separata inliningprov
    & {
        . "$root/tools/inline-search.ps1"
        $attempts = [Collections.Generic.List[string]]::new()
        function ConvertTo-SynthenAssembly($Path) { 'same active source' }
        function Get-SynthenCalls($Source) { 'big', 'small', 'neutral', 'unsupported' }
        function Expand-SynthenCall($Source, $Target) {
            if ($Target -eq 'unsupported') { throw [NotSupportedException]::new('test') }
            "$Source+$Target"
        }
        function Build-InlineTrial($Asm, $Crinkler) {
            $code = [IO.File]::ReadAllText($Asm)
            $attempts.Add($code)
            $bytes = switch ($code) {
                'same active source+big' { 20 }
                'same active source+small' { 25 }
                'same active source+neutral' { 30 }
                'same active source+big+small' { 19 }
                default { throw "Unexpected source $code" }
            }
            [IO.File]::WriteAllText([IO.Path]::ChangeExtension($Asm, '.exe'), 'X' * $bytes)
        }
        Set-Alias -Name "$(Split-Path $pack)/build-song.ps1" -Value Build-InlineTrial
        $bases = foreach ($name in 'first','duplicate') {
            [IO.File]::WriteAllText("$dir/$name.exe", 'X' * 30)
            Get-Item -LiteralPath "$dir/$name.exe"
        }
        $winner = Find-SynthenInlinePlayer $dir $pack $bases
        if ($attempts.Count -ne 4 -or $winner.Length -ne 19 -or $winner.BaseName -ne 'first-combined-small') {
            throw 'Expected independent comparisons and the smallest combined candidate'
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
