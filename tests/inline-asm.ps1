#requires -Version 7.0
# SPEC.md §12 – Separata inliningprov, §7 – Win32-spelare med x87
param([string[]]$Source)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
. "$root/tools/inline-asm.ps1"
. "$root/tools/inline-search.ps1"
$linker = Join-Path (Split-Path (rustc --print target-libdir)) 'bin/rust-lld.exe'
$kernel = (Get-Item "${env:ProgramFiles(x86)}/Windows Kits/10/Lib/*/um/x86/kernel32.lib" |
    Sort-Object FullName | Select-Object -Last 1).FullName
$harness = Get-Content "$PSScriptRoot/support/render.asm" -Raw
$work = Join-Path $root "target/inline-test-$([guid]::NewGuid())"

function Get-RenderHash([string]$Assembly, [int]$Samples) {
    $program = "$Assembly`n$harness"
    [IO.File]::WriteAllText("$work/test.asm", $program)
    & nasm -Werror -f win32 "$work/test.asm" -o "$work/test.obj"
    if ($LASTEXITCODE) { throw 'NASM failed' }
    & $linker -flavor link /machine:x86 /subsystem:console /entry:test_start /safeseh:no "/out:$work/render.exe" "$work/test.obj" $kernel
    if ($LASTEXITCODE) { throw 'Link failed' }
    # Capture raw stereo bytes without PowerShell's text decoding.
    $info = [Diagnostics.ProcessStartInfo]::new("$work/render.exe")
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $file = [IO.File]::Create("$work/render.f32")
    try {
        $process = [Diagnostics.Process]::Start($info)
        try {
            $copy = $process.StandardOutput.BaseStream.CopyToAsync($file)
            if (!$process.WaitForExit(120000)) {
                $process.Kill()
                throw 'Render timed out'
            }
            $null = $copy.GetAwaiter().GetResult()
            if ($process.ExitCode) { throw "Renderer failed with code $($process.ExitCode)" }
            if ($file.Length -ne 8L * $Samples) { throw 'Unexpected frame count' }
        } finally {
            $process.Dispose()
        }
    } finally {
        $file.Dispose()
    }
    (Get-FileHash -LiteralPath "$work/render.f32").Hash
}

$null = New-Item -ItemType Directory -Path $work
try {
    if (!$Source) {
        if (!$env:SYNTHEN_DEMO_DIR) { throw 'Set SYNTHEN_DEMO_DIR to the archived demo directory.' }
        $Source = foreach ($song in 'Shared-Motion', 'song', 'Relay-Room') {
            $path = "$work/$song.asm"
            & "$root/target/release/synthen.exe" --export-asm "$env:SYNTHEN_DEMO_DIR/songs/$song.json" $path | Out-Host
            if ($LASTEXITCODE) { throw "Export failed for $song" }
            $path
        }
    }
    foreach ($path in $Source) {
        $original = Get-Content -LiteralPath $path -Raw
        if ($original -notmatch '(?m)^%define SONG_SAMPLES (\d+)') { throw "Missing sample count in $path" }
        $count = [int]$Matches[1]
        $reference = Get-RenderHash $original $count
        $base = ConvertTo-SynthenAssembly -Path $path
        if ((Get-RenderHash $base $count) -ne $reference) { throw "Preprocessing changed audio in $path" }
        $combined = $base
        $individuals = $combinations = 0
        $targets = @(Get-SynthenCalls -Source $base)
        if (!$targets.Count) { throw "No direct calls in $path" }
        $calls = & nasm -E -f win32 $path | ForEach-Object {
            if ($_ -match '^\s*call\s+(\w+)\s*$') { $Matches[1] }
        }
        if ($LASTEXITCODE -or (Compare-Object @($calls | Sort-Object -Unique) $targets)) {
            throw "Call discovery disagrees with NASM for $path"
        }
        foreach ($target in $targets) {
            Write-Host "$path $target"
            try {
                $single = Expand-SynthenCall -Source $base -Target $target
            } catch [System.NotSupportedException] {
                Write-Host "Unsupported $target ($($_.Exception.Message))"
                continue
            }
            if ($single -eq $base) { throw "No change for $target" }
            if ((Get-RenderHash $single $count) -ne $reference) { throw "Audio changed for $target in $path" }
            $individuals++
            try {
                $combined = Expand-SynthenCall -Source $combined -Target $target
                $combinations++
            } catch [System.NotSupportedException] {
                Write-Host "Unsupported combination with $target ($($_.Exception.Message))"
            }
        }
        if ($combinations -lt 2) { throw "No combination tested in $path" }
        if ((Get-RenderHash $combined $count) -ne $reference) { throw "Combined audio changed in $path" }
        Write-Host "$individuals individual tests and combination of $combinations match $reference"
    }
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force
}
