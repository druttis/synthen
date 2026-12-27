#requires -Version 7.0
# Expand only the active paths in a freshly exported Synthen player.
function ConvertTo-SynthenAssembly([string]$Path) {
    $defines = @(Get-Content -LiteralPath $Path | Where-Object { $_ -cmatch '^%define (SAMPLE_RATE|SONG_SAMPLES) [0-9]+$' })
    if ($defines.Count -ne 2) { throw 'Expected Synthen rate and frame count' }
    $lines = & nasm -E -f win32 $Path
    if ($LASTEXITCODE) { throw "NASM preprocessing failed for $Path" }
    $result = [Text.StringBuilder]::new()
    foreach ($line in $defines + $lines) {
        $text = $line.Trim()
        if (!$text -or $text -match '^%line |^\[warning ') { continue }
        if ($text -match '^\[(section .+|bits 32|global .+)\]$') { $text = $Matches[1] }
        elseif ($text -eq '[sectalign 4]') { $text = 'alignb 4' }
        elseif ($text -eq 'resb (((4) - (($-$$) % (4))) % (4))') { continue }
        elseif ($text -notmatch '^(%|[.\w]+:)') { $text = ' ' + $text }
        $null = $result.Append($text).Append("`n")
    }
    $result.ToString()
}

function Get-SynthenCalls([string]$Source) {
    [regex]::Matches($Source, '(?m)^ +call +(\w+) *$') |
        ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique
}

# Search one target at a time against the same base before trying combinations.
# Reuse identical preprocessed sources across the available strategies.
function Find-SynthenInlinePlayer([string]$Stage, [string]$Linker, [IO.FileInfo[]]$Players, [scriptblock]$Verify) {
    $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    $best = $null
    foreach ($player in $Players) {
        $base = $player.BaseName
        $original = ConvertTo-SynthenAssembly -Path "$Stage/$base.asm"
        if (!$seen.Add($original)) {
            Write-Host "$base inline search reused identical player"
            continue
        }
        $improvements = @()
        foreach ($target in Get-SynthenCalls $original) {
            $name = "$base-inline-$target"
            $file = Measure-SynthenInlinePlayer $Stage $Linker $name $original $target
            if ($file -and $file.Length -lt $player.Length -and (!$Verify -or (& $Verify $base $file))) {
                $improvements += [pscustomobject]@{ Target=$target; File=$file; Size=$file.Length }
            }
        }
        $current = $player
        foreach ($trial in $improvements | Sort-Object Size, Target) {
            if ($current -eq $player) {
                $current = $trial.File
                continue
            }
            $source = [IO.File]::ReadAllText([IO.Path]::ChangeExtension($current.FullName, '.asm'))
            $file = Measure-SynthenInlinePlayer $Stage $Linker "$base-combined-$($trial.Target)" $source $trial.Target
            if ($file -and $file.Length -lt $current.Length -and (!$Verify -or (& $Verify $base $file))) { $current = $file }
        }
        if (!$best -or $current.Length -lt $best.Length) { $best = $current }
    }
    $best
}

function Measure-SynthenInlinePlayer([string]$Stage, [string]$Linker, [string]$Name, [string]$Source, [string]$Target) {
    try {
        $inline = Expand-SynthenCall -Source $Source -Target $Target
    } catch [System.NotSupportedException] {
        Write-Host "$Name skipped: $($_.Exception.Message)"
        return
    }
    $path = "$Stage/$Name.asm"
    [IO.File]::WriteAllText($path, $inline)
    & "$PSScriptRoot/build-song.ps1" -Asm $path -Crinkler $Linker | Out-Host
    $file = Get-Item -LiteralPath "$Stage/$Name.exe"
    if (!$file.Length) { throw "Empty executable for $Name" }
    Write-Host "$Name $($file.Length) bytes"
    $file
}
