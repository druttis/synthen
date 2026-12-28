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
if (!$env:SYNTHEN_DEMO_DIR) { throw 'Set SYNTHEN_DEMO_DIR to the archived demo directory.' }
$song = Join-Path $env:SYNTHEN_DEMO_DIR 'songs/song.json'
$dir = Join-Path $root "target/pack test $([guid]::NewGuid())"
$null = New-Item -ItemType Directory -Path $dir
$exe = Join-Path $dir 'winning song.exe'
$asm = [IO.Path]::ChangeExtension($exe, '.asm')
try {
    # Control export and link results independently of installed tools.
    # These aliases live only inside the test block.
    & {
        # SPEC.md §19.4 – Packning och urval
        $mismatch = ''
        $orderSizes = @{}
        $rendered = [Collections.Generic.List[string]]::new()
        function Read-TestSource($Path) { [IO.File]::ReadAllLines($Path)[0] }
        function Export-TestVariants($flag, $inputSong, $stage) {
            # SPEC.md §20.11 – Jämförelse, verifiering och urval
            if ($flag -eq '--size-variants') {
                if (!$budget -or (Read-TestSource $inputSong) -ne 'shared-frequency') {
                    throw 'Size trials must start from the winning ASM and only with a positive budget'
                }
                $null = New-Item -ItemType Directory -Path $stage
                foreach ($trialName in $trialNames) {
                    [IO.File]::WriteAllText("$stage/$trialName.asm", $trialName)
                }
                $global:LASTEXITCODE = 0
                return
            }
            if ($flag -ne '--export-variants' -or $inputSong -ne $song) { throw 'Unexpected export arguments' }
            if (($args -join ' ') -ne "$expectedOptions --opcode-orders") { throw "Unexpected options $args" }
            if ($failure -eq 'export') {
                $global:LASTEXITCODE = 1
                return
            }
            foreach ($variant in $testVariants) {
                foreach ($suffix in '', '-frequency', '-reverse') {
                    $name = "$variant$suffix"
                    [IO.File]::WriteAllLines("$stage/$name.asm", [string[]]@($name,'; opcode-histogram: 0=2 1=3','; patch-bytes: 12'))
                }
            }
            $global:LASTEXITCODE = 0
        }
        function Build-TestVariant($Asm, $Crinkler) {
            if ($Crinkler -ne $pack) { throw 'Unexpected linker' }
            $name = Read-TestSource $Asm
            if ($failure -eq $name) { throw 'Test failure' }
            $base = $name -replace '-(frequency|reverse)$', ''
            if ($base -eq $name) { $builds.Add($name) }
            $bytes = if ($orderSizes.ContainsKey($name)) { $orderSizes[$name] } else { $sizes[$base] }
            [IO.File]::WriteAllText([IO.Path]::ChangeExtension($Asm, '.exe'), $name.PadRight($bytes))
        }
        function Render-TestVariant($Asm, $Output) {
            $name = Read-TestSource $Asm
            $rendered.Add($name)
            $base = $name -replace '-(frequency|reverse)$', ''
            if ($name.StartsWith('trial-')) { $base = 'shared' }
            $tail = if ($name -eq $mismatch) { '1' } else { '0' }
            # Move the differing byte beyond the first buffer when exercising rejection.
            if ($mismatch -and $base -eq 'shared') { $base = $base.PadRight(1MB) }
            [IO.File]::WriteAllText($Output, "$base$tail")
        }
        Set-Alias -Name (Join-Path $root 'target/release/synthen.exe') -Value Export-TestVariants
        Set-Alias -Name "$(Split-Path $pack)/build-song.ps1" -Value Build-TestVariant
        Set-Alias -Name "$(Split-Path $pack)/render-pcm.ps1" -Value Render-TestVariant
        $sizes = @{ specialized = 30; shared = 30; hybrid = 30; compact = 30; 'compact-original' = 30 }
        $testVariants = 'specialized', 'shared', 'hybrid', 'compact'
        $expectedOptions = '--byte-pool'
        $failure = ''
        foreach ($expected in 'specialized', 'shared', 'hybrid', 'compact', 'compact-original') {
            # The optional candidate ties with compact, then wins strictly.
            if ($expected -eq 'compact') { $testVariants += 'compact-original' }
            $builds = [Collections.Generic.List[string]]::new()
            & $pack -Song $song -Output $exe -Crinkler $pack | Out-Null
            if (($builds -join ',') -ne ($testVariants -join ',') -or
                (Read-TestSource $asm) -ne $expected -or
                [IO.File]::ReadAllText($exe) -ne $expected.PadRight($sizes[$expected])) {
                throw "Incorrect winner, expected $expected"
            }
            $sizes[$expected] = 40
        }
        foreach ($failure in 'export', 'hybrid', 'compact', 'compact-original') {
            try {
                & $pack -Song $song -Output $exe -Crinkler $pack | Out-Null
                throw 'Expected failure'
            } catch {
                $reason = if ($failure -eq 'export') { 'Variant export failed' } else { 'Test failure' }
                if ($_.Exception.Message -ne $reason) { throw }
            }
            if ((Read-TestSource $asm) -ne 'compact-original' -or
                [IO.File]::ReadAllText($exe) -ne 'compact-original'.PadRight(30)) {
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
            if (!$blocked -or (Read-TestSource $asm) -ne 'compact-original' -or
                [IO.File]::ReadAllText($exe) -ne 'compact-original'.PadRight(30)) {
                throw 'Locked executable left mismatched files'
            }
        }
        $failure = ''
        $searched = [Collections.Generic.List[string]]::new()
        $inlineName = ''
        function Find-TestInlinePlayer($stage, $linker, $players) {
            foreach ($player in $players) {
                if ($player.BaseName -notmatch '-(frequency|reverse)$') { $searched.Add($player.BaseName) }
            }
            if ($inlineName) {
                $name = Join-Path $stage $inlineName
                [IO.File]::WriteAllText("$name.asm", $inlineName)
                [IO.File]::WriteAllText("$name.exe", $inlineName.PadRight(34))
                return Get-Item "$name.exe"
            }
            $players[0]
        }
        Set-Alias -Name Find-SynthenInlinePlayer -Value Find-TestInlinePlayer
        & $pack -Song $song -Output $exe -Crinkler $pack -OptimizeCalls | Out-Null
        if (($searched -join ',') -ne ($testVariants -join ',')) {
            throw 'Call search did not consider all exported players'
        }

        # SPEC.md §14 – DSP-patternmatchning och automatisk outlining
        # SPEC.md §17.8 – Anrop vid packning
        $expectedOptions = '--byte-pool'
        $testVariants += 'specialized-outline'
        $sizes.specialized = 36
        $sizes['specialized-outline'] = 27
        & $pack -Song $song -Output $exe -Crinkler $pack | Out-Null
        if ((Read-TestSource $asm) -ne 'specialized-outline') {
            throw 'Automatic project calls were skipped'
        }
        $testVariants = @($testVariants | Where-Object { $_ -ne 'specialized-outline' })
        $expectedOptions = '--outline --byte-pool'
        $sizes.specialized = 36
        $builds.Clear()
        & $pack -Song $song -Output $exe -Crinkler $pack -Outline | Out-Null
        if (($builds -join ',') -ne ($testVariants -join ',')) {
            throw 'An outline request with no matches must retain all ordinary candidates'
        }
        $expectedOptions = '--outline --byte-pool --extended'
        $testVariants += 'specialized-outline', 'shared-param', 'compact-original-param'
        $sizes['specialized-outline'] = 36
        $sizes['shared-param'] = 37
        $sizes['compact-original-param'] = 38
        foreach ($expected in 'specialized', 'specialized-outline', 'compact-original-param') {
            $searched.Clear()
            $builds.Clear()
            & $pack -Song $song -Output $exe -Crinkler $pack -Outline -OptimizeCalls -ExtendedPrecision | Out-Null
            if (($searched -join ',') -ne ($testVariants -join ',') -or
                ($builds -join ',') -ne ($testVariants -join ',') -or
                (Read-TestSource $asm) -ne $expected -or
                [IO.File]::ReadAllText($exe) -ne $expected.PadRight($sizes[$expected])) {
                throw "Incorrect outlining candidates or winner, expected $expected"
            }
            $sizes['specialized-outline'] = 35
            if ($expected -eq 'specialized-outline') { $sizes['compact-original-param'] = 34 }
        }
        $failure = 'shared-param'
        try {
            & $pack -Song $song -Output $exe -Crinkler $pack -Outline -ExtendedPrecision | Out-Null
            throw 'Expected outlining candidate failure'
        } catch {
            if ($_.Exception.Message -ne 'Test failure') { throw }
        }
        if ((Read-TestSource $asm) -ne 'compact-original-param' -or
            [IO.File]::ReadAllText($exe) -ne 'compact-original-param'.PadRight(34)) {
            throw 'Failed outlining run changed previous output'
        }
        $failure = ''
        $inlineName = 'specialized-inline-common_0'
        & $pack -Song $song -Output $exe -Crinkler $pack -Outline -OptimizeCalls -ExtendedPrecision | Out-Null
        if ((Read-TestSource $asm) -ne $inlineName) {
            throw 'An inlined ordinary player must beat a tied outlining candidate'
        }

        # SPEC.md §15 – Normaliserade konstanter vid packning
        $inlineName = ''
        $testVariants += 'shared-byte', 'shared-bss-byte', 'specialized-outline-byte',
            'specialized-outline-bss-byte', 'compact-original-param-byte'
        $sizes['shared-bss-byte'] = 35
        $sizes['specialized-outline-byte'] = 35
        $sizes['specialized-outline-bss-byte'] = 34
        $sizes['compact-original-param-byte'] = 36
        foreach ($size in 35, 34, 33) {
            $sizes['shared-byte'] = $size
            $searched.Clear()
            $builds.Clear()
            & $pack -Song $song -Output $exe -Crinkler $pack -Outline -OptimizeCalls -ExtendedPrecision | Out-Null
            $expected = if ($size -lt 34) { 'shared-byte' } else { 'compact-original-param' }
            if (($searched -join ',') -ne ($testVariants -join ',') -or
                ($builds -join ',') -ne ($testVariants -join ',') -or
                (Read-TestSource $asm) -ne $expected -or
                [IO.File]::ReadAllText($exe) -ne $expected.PadRight($sizes[$expected])) {
                throw "Incorrect byte pool candidates or winner, expected $expected"
            }
        }
        $sizes['shared-byte'] = 34
        $sizes['compact-original-param'] = 35
        $inlineName = 'shared-param-combined-common_0'
        & $pack -Song $song -Output $exe -Crinkler $pack -Outline -OptimizeCalls -ExtendedPrecision | Out-Null
        if ((Read-TestSource $asm) -ne $inlineName) {
            throw 'An inlined outlining candidate must beat a tied byte pool'
        }
        $sizes['compact-original-param'] = 34
        $sizes['shared-byte'] = 35
        $inlineName = 'shared-bss-byte-inline-common_0'
        & $pack -Song $song -Output $exe -Crinkler $pack -Outline -OptimizeCalls -ExtendedPrecision | Out-Null
        if ((Read-TestSource $asm) -ne 'compact-original-param') {
            throw 'An inlined byte pool must lose a tie against an outlining candidate'
        }
        $expectedOptions = '--byte-pool'
        $testVariants = 'specialized', 'shared', 'hybrid', 'compact', 'shared-byte', 'shared-bss-byte'
        & $pack -Song $song -Output $exe -Crinkler $pack | Out-Null
        if ((Read-TestSource $asm) -ne 'shared-byte') {
            throw 'Default packing must try byte pools even without outlining or inlining'
        }
        $sizes['shared-bss-byte'] = 34
        & $pack -Song $song -Output $exe -Crinkler $pack | Out-Null
        if ((Read-TestSource $asm) -ne 'shared-bss-byte') {
            throw 'Default packing must select the smaller pool with EBX in BSS'
        }

        # SPEC.md §19.3 – Verifiering
        # SPEC.md §19.4 – Packning och urval
        $testVariants = 'specialized', 'shared', 'hybrid', 'compact'
        $sizes = @{ specialized = 40; shared = 40; hybrid = 40; compact = 40 }
        $orderSizes = @{ 'specialized-reverse' = 39; 'shared-frequency' = 39 }
        foreach ($expected in 'shared-frequency', 'specialized-reverse', 'specialized') {
            $rendered.Clear()
            $messages = & $pack -Song $song -Output $exe -Crinkler $pack 6>&1 | Out-String
            if ($rendered.Count -ne 12 -or (Read-TestSource $asm) -ne $expected -or
                [IO.File]::ReadAllText($exe).Trim() -ne $expected -or
                $messages -notmatch 'specialized-reverse 39 bytes delta=(-1|0) PCM=identical ; patch-bytes: 12 ; opcode-histogram: 0=2 1=3') {
                throw "Incorrect opcode comparison, expected $expected"
            }
            if ($expected -eq 'shared-frequency') {
                $mismatch = 'shared-frequency'
                $orderSizes['shared-frequency'] = 27
            } else {
                if ($messages -notmatch 'shared-frequency 27 bytes delta=-13 PCM=mismatch') {
                    throw 'One changed PCM byte was not reported'
                }
                $sizes.specialized = 39
            }
        }

        # SPEC.md §20.11 – Jämförelse, verifiering och urval
        $orderSizes = @{ 'shared-frequency' = 36 }
        $trialNames = 'trial-a', 'trial-b', 'trial-c', 'trial-d', 'trial-e'
        $sizes['trial-a'] = 36  # tie with reference
        $sizes['trial-b'] = 18  # changed PCM beyond first buffer
        $sizes['trial-c'] = 16  # linker failure
        $sizes['trial-d'] = 32  # first verified improvement
        $sizes['trial-e'] = 25  # outside budget
        $mismatch = 'trial-b'
        $failure = 'trial-c'
        foreach ($budget in 0..4) {
            $rendered.Clear()
            & $pack -Song $song -Output $exe -Crinkler $pack -SizeBudget $budget 3>&1 6>&1 | Out-Null
            $attempts = @($rendered | Where-Object { $_ -like 'trial-*' })
            if ($attempts.Count -ne $budget -or
                ($attempts -join ',') -ne (($trialNames | Select-Object -First $budget) -join ',')) {
                throw "Incorrect size search for budget $budget"
            }
            $expected = if ($budget -lt 4) { 'shared-frequency' } else { 'trial-d' }
            $length = if ($budget -lt 4) { 36 } else { 32 }
            if ((Read-TestSource $asm) -ne $expected -or
                [IO.File]::ReadAllText($exe) -ne $expected.PadRight($length)) {
                throw "Wrong ASM/EXE pair for budget $budget, expected $expected"
            }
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
