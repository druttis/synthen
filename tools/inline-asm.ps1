#requires -Version 7.0
# Input is the active NASM -E output from ConvertTo-SynthenAssembly.
# Only routines emitted by the Synthen exporter have a known calling convention.
function Expand-SynthenCall([string]$Source, [string]$Target) {
    if ($Target -cnotmatch '^(seq_render|seq_send|render_section|render_globals|history_store|random_float|vm_(run|round|floor|fract|afract|to_int|(?:sin|exp2)(?:_full)?)|(?:common|resume|outline)_\d+)$') {
        throw [NotSupportedException]::new("Unknown player routine $Target")
    }

    $calls = [regex]::Matches($Source, "(?m)^ +call +$Target *`n")
    # Refuse recursion, aliases, pointers, and other entries into a routine
    # whose definition will disappear. Calls are the only allowed references.
    if (!$calls.Count -or [regex]::Matches($Source, "\b$Target\b").Count -ne $calls.Count + 1) {
        throw [NotSupportedException]::new("Expected only direct calls to $Target")
    }

    if ($Target -ceq 'vm_run') {
        # vm_next dispatches indirectly. With one caller, every END opcode
        # can use that caller's epilogue directly, preserving the outer RET.
        $entry = '(?m)^node_end:\n +ret\nvm_run:\n +mov ebx, *vm_tmp\nvm_next:\n'
        $exit = '(?m)^ +call vm_run\n +popad\n +ret\n'
        if ($calls.Count -ne 1 -or $Source -cnotmatch $entry -or $Source -cnotmatch $exit) {
            throw [NotSupportedException]::new('VM dispatch requires one caller ending in popad and ret')
        }
        return ($Source -creplace $entry, "node_end:`n popad`n ret`nvm_next:`n") -creplace $exit, " mov ebx, vm_tmp`n jmp vm_next`n"
    }

    # A non-local label or section begins the next routine or data block.
    $routine = [regex]::Match($Source, "(?ms)^${Target}:`n(.*?)(?=^(?:\w+:| *section )|\z)")
    $body = $routine.Groups[1].Value
    if (!$routine.Success -or $body -cnotmatch ' (ret|jmp vm_round)\n\z' -or
        $body -cmatch "(?m)^ +call $Target$" -or
        $body -cmatch '(?m)^ +(?:j\w+|loop) +(?!\.|vm_round$)\S') {
        throw [NotSupportedException]::new("No self-contained return path for $Target")
    }

    # Macro labels from history operations are unique in the preprocessed
    # source. Make them local before copying, just like ordinary dot labels.
    $body = $body -creplace '\.\.@(\d+)\.', '.macro_$1_'
    $body = $body -creplace '(?m)^ +(?=\.\w+:)', ''
    $body = $body -creplace '(?<![\w.])\.(\w+)', '.inline_INDEX_local_$1'
    # Math helpers tail-call vm_round, sometimes via a conditional branch.
    # A jump there would consume the caller's return address after inlining.
    if ($body -cmatch '\bvm_round\b') {
        $round = [regex]::Match($Source, '(?m)^vm_round:\n((?: +fstp dword \[ebx\]\n +fld dword \[ebx\]\n)?) +ret\n')
        if (!$round.Success) {
            throw [NotSupportedException]::new('Unrecognized vm_round epilogue')
        }
        $body = $body -creplace '\bvm_round\b', '.inline_INDEX_round'
        $body = $body -creplace ' +jmp \.inline_INDEX_round\n\z', ''
        $body += ".inline_INDEX_round:`n" + $round.Groups[1].Value + " ret`n"
    }
    $body = $body -creplace ' +ret\n\z', ''
    if ($body -cmatch '(?m)^ +ret$') {
        $body = $body -creplace '(?m)^ +ret$', ' jmp .inline_INDEX_end'
        $body += ".inline_INDEX_end:`n"
    }

    # Dot labels keep every copy inside the enclosing caller's NASM scope.
    # A later pass may inline that entire caller and rename the copies again.
    $sourceWithoutDefinition = $Source.Remove($routine.Index, $routine.Length)
    $pieces = [regex]::Split($sourceWithoutDefinition, "(?m)^ +call +$Target *`n")
    $result = [Text.StringBuilder]::new($pieces[0])
    for ($i = 1; $i -lt $pieces.Length; $i++) {
        $copy = $body.Replace('.inline_INDEX_', ".inline_${Target}_${i}_")
        $null = $result.Append($copy).Append($pieces[$i])
    }
    $result.ToString()
}
