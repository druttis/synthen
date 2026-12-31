#requires -Version 7.0
# SPEC.md §15 – Normaliserade konstanter vid packning
# SPEC.md §14 – DSP-patternmatchning och automatisk outlining
# SPEC.md §13 – Tidig konstantvikning och färre röstplatser
# SPEC.md §12 – Exportoptimering
# SPEC.md §7 – Jämförelse av packade nodrutiner
param([string]$Crinkler)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$pack = Join-Path $root 'tools/pack-song.ps1'
# The mock exporter only needs an existing input path.
$song = $PSCommandPath
if ($Crinkler) {
    if (!$env:SYNTHEN_DEMO_DIR) { throw 'Set SYNTHEN_DEMO_DIR to the archived demo directory.' }
    $song = Join-Path $env:SYNTHEN_DEMO_DIR 'songs/song.json'
}
$dir = Join-Path $root "target/pack test $([guid]::NewGuid())"
$null = New-Item -ItemType Directory -Path $dir
$exe = Join-Path $dir 'winning song.exe'
$asm = [IO.Path]::ChangeExtension($exe, '.asm')
try {
    # SPEC.md §82.4 – Tabellfri standardexport
    & {
        function Test-PackArguments {
            $expected = @('--pack-exe', $song, $exe, '--crinkler', $pack, '--size-budget', '42', '--optimize-calls', '--outline')
            if (($args -join "`n") -cne ($expected -join "`n")) { throw "Unexpected arguments $args" }
            [IO.File]::WriteAllText($exe, 'packed')
            [IO.File]::WriteAllText($asm, 'source')
            $global:LASTEXITCODE = 0
        }
        Set-Alias -Name (Join-Path $root 'target/release/synthen.exe') -Value Test-PackArguments
        $files = & $pack -Song $song -Output $exe -Crinkler $pack -SizeBudget 42 -OptimizeCalls -Outline
        if ($files.Count -ne 2 -or $files[0].FullName -ne $exe -or $files[1].FullName -ne $asm) {
            throw 'Expected both output paths'
        }
    }
    # SPEC.md §14 – DSP-patternmatchning och automatisk outlining
    & {
        . "$root/tools/inline-asm.ps1"
        . "$root/tools/inline-search.ps1"
        $calls = "node_0:`n push eax`n lea eax, [edi+4]`n call outline_0`n pop eax`n call outline_1`n jmp vm_next`n"
        $source = $calls + "outline_0:`n fld dword [eax]`n ret`noutline_1:`n faddp st1, st0`n ret`n"
        foreach ($target in Get-SynthenCalls $source) {
            $source = Expand-SynthenCall $source $target
        }
        if ($source -cne $calls.Replace('call outline_0','fld dword [eax]').Replace('call outline_1','faddp st1, st0')) {
            throw 'Inlining must preserve the address setup, saved register and surrounding instructions'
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
        # SPEC.md §19.3 – Verifiering
        $winner = Find-SynthenInlinePlayer $dir $pack $bases -Verify {
            param($BaseName, $Trial)
            $BaseName -eq 'first' -and $Trial.BaseName -eq 'first-inline-small'
        }
        if ($winner.BaseName -ne 'first-inline-small') {
            throw 'Rejected PCM must not win or seed combined inlining'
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
