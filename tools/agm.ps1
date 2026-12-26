# Pass AGM CLI arguments through unchanged after the Synthen defaults.
$ErrorActionPreference = 'Stop'
$version = '1.0.2'
$sha256 = '551deea0a84b419fa2dcb4eb2a600dd5db31ea3f43a6bb052e7571d89f0b1588'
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
$options = @('--bits','32','--format','win32','--features','x87')
if ($args -notcontains '--goal') { $options += @('--goal','size') }
if ($args -notcontains 'compressed-size') { $options += '--strict' }
& $java --enable-native-access=ALL-UNNAMED -cp "$install/lib/*" org.dru.agm.asm.source.AsmCli @options @args
exit $LASTEXITCODE
