# Render the uncompressed x87 export with the ABI, bounds and repeatability
# checks from the Win32 harness. Do not start the WinMM player.
param(
    [Parameter(Mandatory)][string]$Asm,
    [Parameter(Mandatory)][string]$Output
)
$ErrorActionPreference = 'Stop'
$source = (Get-Item -LiteralPath $Asm).FullName
$destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
$frames = @(Select-String -LiteralPath $source -Pattern '^%define SONG_SAMPLES (\d+)$')
if ($frames.Count -ne 1) { throw "Missing or ambiguous SONG_SAMPLES in $Asm" }
$bytes = 8L * [long]$frames[0].Matches[0].Groups[1].Value
if (!$bytes) { throw "Empty song in $Asm" }
# Two renders, allowing 1 ms per stereo frame on slow machines.
$timeout = [Math]::Max(240.0, $bytes / 8000.0)
$libdir = rustc --print target-libdir
if ($LASTEXITCODE) { throw 'Cannot locate Rust toolchain' }
$lld = Join-Path (Split-Path $libdir) 'bin/rust-lld.exe'
$kernel = (Get-Item "${env:ProgramFiles(x86)}/Windows Kits/10/Lib/*/um/x86/kernel32.lib" |
    Sort-Object FullName | Select-Object -Last 1).FullName
$temp = Join-Path (Split-Path $destination) ([IO.Path]::GetRandomFileName())
try {
    & nasm -Werror -f win32 -p $source "$PSScriptRoot/../tests/support/render.asm" -o "$temp.obj"
    if ($LASTEXITCODE) { throw "NASM failed for $Asm" }
    & $lld -flavor link /machine:x86 /subsystem:console /entry:test_start /safeseh:no "/out:$temp.exe" "$temp.obj" $kernel
    if ($LASTEXITCODE) { throw "Link failed for $Asm" }
    $info = [Diagnostics.ProcessStartInfo]::new("$temp.exe")
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $file = [IO.File]::Create("$temp.raw")
    try {
        $process = [Diagnostics.Process]::Start($info)
        try {
            $copy = $process.StandardOutput.BaseStream.CopyToAsync($file)
            $clock = [Diagnostics.Stopwatch]::StartNew()
            while (!$process.WaitForExit(1000)) {
                if ($copy.IsFaulted) { $null = $copy.GetAwaiter().GetResult() }
                if ($clock.Elapsed.TotalSeconds -gt $timeout) { throw "Render timed out for $Asm" }
            }
            $null = $copy.GetAwaiter().GetResult()
            if ($process.ExitCode -or $file.Length -ne $bytes) {
                throw "Render failed for $Asm ($($process.ExitCode), $($file.Length) of $bytes bytes)"
            }
        } finally {
            if (!$process.HasExited) { $process.Kill(); $process.WaitForExit() }
            $process.Dispose()
        }
    } finally { $file.Dispose() }
    [IO.File]::Move("$temp.raw", $destination)
} finally {
    foreach ($extension in 'obj', 'exe', 'raw') { [IO.File]::Delete("$temp.$extension") }
}
