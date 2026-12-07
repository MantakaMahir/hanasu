param(
    [Parameter(Mandatory)][string] $IdentityName,
    [Parameter(Mandatory)][string] $Publisher,
    [Parameter(Mandatory)][string] $PublisherDisplayName,
    [string] $DisplayName = 'Hanasu',
    [string] $TargetDir = 'target'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$target = Join-Path $root $TargetDir
if ([IO.Path]::IsPathRooted($TargetDir)) { $target = $TargetDir }
$binary = Get-Item -LiteralPath (Join-Path $target 'release/hanasu-dictation.exe')
$version = (Select-String -Path "$root/Cargo.toml" -Pattern '^version = "([0-9.]+)"$').Matches[0].Groups[1].Value
if ($binary.VersionInfo.ProductVersion.Trim() -ne $version) { throw 'Rebuild the Windows release executable first.' }

$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
if (-not $sdk) { throw 'Install a Windows SDK with the MakeAppx tool.' }

Add-Type -AssemblyName System.Drawing
$stage = Join-Path $target ('store-' + [guid]::NewGuid())
$output = Join-Path $target 'packages'
New-Item -ItemType Directory -Path "$stage/Assets", $output -Force | Out-Null
try {
    Copy-Item -LiteralPath $binary.FullName -Destination "$stage/Hanasu.exe"
    Copy-Item -LiteralPath "$root/LICENSE", "$root/NOTICE.md", "$root/THIRD-PARTY-LICENSES.txt" -Destination $stage
    Copy-Item -Path "$root/ui/fonts/*-OFL.txt" -Destination $stage

    $icon = [Drawing.Image]::FromFile("$root/assets/hanasu.png")
    try {
        foreach ($size in 44, 50, 150) {
            $logo = [Drawing.Bitmap]::new($icon, $size, $size)
            try { $logo.Save("$stage/Assets/Logo$size.png", [Drawing.Imaging.ImageFormat]::Png) }
            finally { $logo.Dispose() }
        }
    } finally { $icon.Dispose() }

    $name = [Security.SecurityElement]::Escape($IdentityName)
    $subject = [Security.SecurityElement]::Escape($Publisher)
    $publisherName = [Security.SecurityElement]::Escape($PublisherDisplayName)
    $title = [Security.SecurityElement]::Escape($DisplayName)
    @"
<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
         xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
         xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
         IgnorableNamespaces="uap rescap">
  <Identity Name="$name" Version="$version.0" Publisher="$subject" ProcessorArchitecture="x64" />
  <Properties>
    <DisplayName>$title</DisplayName>
    <PublisherDisplayName>$publisherName</PublisherDisplayName>
    <Description>Push-to-talk desktop dictation.</Description>
    <Logo>Assets\Logo50.png</Logo>
  </Properties>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.22621.0" />
  </Dependencies>
  <Resources><Resource Language="en-us" /></Resources>
  <Applications>
    <Application Id="Hanasu" Executable="Hanasu.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="$title" Description="Push-to-talk desktop dictation."
                          Square150x150Logo="Assets\Logo150.png" Square44x44Logo="Assets\Logo44.png"
                          BackgroundColor="transparent" />
    </Application>
  </Applications>
  <Capabilities><rescap:Capability Name="runFullTrust" /></Capabilities>
</Package>
"@ | Set-Content -LiteralPath "$stage/AppxManifest.xml" -Encoding utf8

    & $sdk.FullName pack /d $stage /p "$output/Hanasu-Windows-x64.msix" /o
    if ($LASTEXITCODE -ne 0) { throw "MakeAppx failed with exit code $LASTEXITCODE." }
} finally {
    Remove-Item -LiteralPath $stage -Recurse -Force
}
