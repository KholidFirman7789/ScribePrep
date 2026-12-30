$ErrorActionPreference = 'Stop'

$resourceDir = Join-Path $PSScriptRoot '..\src-tauri\resources'
$ffmpegPath = Join-Path $resourceDir 'ffmpeg.exe'
$ffprobePath = Join-Path $resourceDir 'ffprobe.exe'
$licensePath = Join-Path $resourceDir 'LICENSE-FFmpeg.txt'
$buildInfoPath = Join-Path $resourceDir 'FFmpeg-build-info.txt'

if ((Test-Path $ffmpegPath) -and (Test-Path $ffprobePath) -and (Test-Path $licensePath) -and (Test-Path $buildInfoPath)) {
    Write-Host 'FFmpeg dan FFprobe sudah tersedia di src-tauri/resources.'
    exit 0
}

$version = '9.1'
$archiveUrl = "https://github.com/GyanD/codexffmpeg/releases/download/$version/ffmpeg-$version-essentials_build.zip"
$expectedSha256 = 'B9BBBB3ACECE000CBEEC994F856649354E52C773807841E78908374B24D658FD'
$workDir = Join-Path ([System.IO.Path]::GetTempPath()) ("scribeprep-ffmpeg-" + [guid]::NewGuid().ToString('N'))
$archivePath = Join-Path $workDir 'ffmpeg.zip'

try {
    New-Item -ItemType Directory -Path $workDir | Out-Null
    New-Item -ItemType Directory -Path $resourceDir -Force | Out-Null
    Write-Host "Mengunduh FFmpeg $version Essentials..."
    Invoke-WebRequest -Uri $archiveUrl -OutFile $archivePath

    $actualSha256 = (Get-FileHash -Path $archivePath -Algorithm SHA256).Hash
    if ($actualSha256 -ne $expectedSha256) {
        throw "Checksum FFmpeg tidak cocok. Diharapkan $expectedSha256, didapat $actualSha256."
    }

    $extractDir = Join-Path $workDir 'extracted'
    Expand-Archive -Path $archivePath -DestinationPath $extractDir
    $buildDir = Get-ChildItem -Path $extractDir -Directory | Where-Object {
        (Test-Path (Join-Path $_.FullName 'bin\ffmpeg.exe')) -and
        (Test-Path (Join-Path $_.FullName 'bin\ffprobe.exe'))
    } | Select-Object -First 1
    if (-not $buildDir) {
        throw 'Arsip FFmpeg tidak berisi ffmpeg.exe dan ffprobe.exe pada folder bin.'
    }

    $licenseSource = Join-Path $buildDir.FullName 'LICENSE.txt'
    if (-not (Test-Path $licenseSource)) {
        throw 'File LICENSE.txt tidak ditemukan di arsip FFmpeg.'
    }

    Copy-Item (Join-Path $buildDir.FullName 'bin\ffmpeg.exe') $ffmpegPath -Force
    Copy-Item (Join-Path $buildDir.FullName 'bin\ffprobe.exe') $ffprobePath -Force
    Copy-Item $licenseSource $licensePath -Force
    @(
        "FFmpeg $version Essentials Build (GyanD / gyan.dev)"
        "Archive: $archiveUrl"
        "SHA-256: $actualSha256"
        'License: GNU GPL version 3; see LICENSE-FFmpeg.txt.'
    ) | Set-Content -Path $buildInfoPath -Encoding utf8

    Write-Host "FFmpeg $version dan FFprobe berhasil disiapkan di $resourceDir."
}
finally {
    if (Test-Path $workDir) {
        Remove-Item -LiteralPath $workDir -Recurse -Force
    }
}
