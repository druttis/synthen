# Pass AGM CLI arguments through unchanged after the Synthen defaults.
$ErrorActionPreference = 'Stop'
$version = '1.0.1'
$sha256 = 'd1ca33f21206d310619fc945f4b34ad39ed74b09d501b11149bb4602abb80db2'
$cache = Join-Path $PSScriptRoot '../target/tools'
$archive = Join-Path $cache "agm-$version.zip"
$java = if ($env:JAVA_HOME) { Join-Path $env:JAVA_HOME 'bin/java.exe' } else { 'java' }
$null = Get-Command $java
$null = New-Item -ItemType Directory -Force -Path $cache

if (!(Test-Path -LiteralPath $archive)) {
    $url = "https://github.com/druttis/agm/releases/download/v$version/agm-$version.zip"
    $part = "$archive.$PID.part"
    try {
        Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $part
        if ((Get-FileHash $part -Algorithm SHA256).Hash -ne $sha256) { throw 'AGM download failed SHA-256 verification' }
        Move-Item -LiteralPath $part -Destination $archive
    } finally {
        if (Test-Path -LiteralPath $part) { Remove-Item -LiteralPath $part }
    }
}
if ((Get-FileHash $archive -Algorithm SHA256).Hash -ne $sha256) {
    throw "Invalid AGM archive. Remove $archive and retry."
}
$install = Join-Path $cache "agm-$version"
if (!(Test-Path -LiteralPath "$install/.ready")) {
    Expand-Archive -LiteralPath $archive -DestinationPath $cache -Force
    New-Item -Path "$install/.ready" -ItemType File -Force | Out-Null
}
& $java --enable-native-access=ALL-UNNAMED -cp "$install/lib/*" org.dru.agm.asm.source.AsmCli --bits 32 --format win32 --features x87 --goal size --strict @args
exit $LASTEXITCODE
