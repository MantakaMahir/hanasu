$ErrorActionPreference = 'Stop'

Push-Location (Join-Path $PSScriptRoot '..')
try {
    $version = (Select-String -Path Cargo.toml -Pattern '^version = "([0-9.]+)"$').Matches[0].Groups[1].Value
    $binary = 'target/release/hanasu-dictation.exe'
    if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) {
        throw 'Run cargo build --locked --release for Windows x64 before packaging.'
    }

    $tools = New-Item -ItemType Directory -Force target/windows-installer
    $compiler = Join-Path $tools.FullName 'inno/ISCC.exe'
    if (-not (Test-Path -LiteralPath $compiler -PathType Leaf)) {
        $innoSetup = Join-Path $tools.FullName 'innosetup-6.7.4.exe'
        $innoUrl = 'https://github.com/jrsoftware/issrc/releases/download/is-6_7_4/innosetup-6.7.4.exe'
        Invoke-WebRequest -Uri $innoUrl -OutFile $innoSetup
        $expected = 'a549929319f9120716677c685535ca4671e4b937b5fdc87e2585f32d8eb30e8c'
        if ((Get-FileHash -Algorithm SHA256 -LiteralPath $innoSetup).Hash -ne $expected) {
            throw 'The Inno Setup download did not match the expected SHA-256.'
        }
        $installDir = Split-Path -Parent $compiler
        $install = Start-Process -FilePath $innoSetup -ArgumentList @(
            '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CURRENTUSER', "/DIR=`"$installDir`"", '/PORTABLE=1'
        ) -Wait -PassThru
        if ($install.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $compiler -PathType Leaf)) {
            throw "Could not extract Inno Setup (exit code $($install.ExitCode))."
        }
    }

    $bootstrapper = Join-Path $tools.FullName 'MicrosoftEdgeWebview2Setup.exe'
    if (-not (Test-Path -LiteralPath $bootstrapper -PathType Leaf)) {
        Invoke-WebRequest -Uri 'https://go.microsoft.com/fwlink/?linkid=2124703' -OutFile $bootstrapper
    }
    $signature = Get-AuthenticodeSignature -LiteralPath $bootstrapper
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.GetNameInfo('SimpleName', $false) -ne 'Microsoft Corporation') {
        throw 'The WebView2 bootstrapper is missing a valid Microsoft signature.'
    }

    New-Item -ItemType Directory -Force target/packages | Out-Null
    & $compiler "/DAppVersion=$version" scripts/windows-installer.iss
    if ($LASTEXITCODE -ne 0) {
        throw "Windows Setup build failed (ISCC exit code $LASTEXITCODE)."
    }
    Copy-Item -LiteralPath $binary -Destination target/packages/Hanasu-Windows-x64.exe
} finally {
    Pop-Location
}
