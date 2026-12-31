# Pastes into real terminal windows and checks that the text arrives on one line and nothing
# runs before Enter. Takes over the keyboard focus, so run it on a CI machine, not your own.
$ErrorActionPreference = 'Stop'
$work = Join-Path ([IO.Path]::GetTempPath()) 'hanasu-terminals'
New-Item -ItemType Directory -Force $work | Out-Null
Set-Content "$work/read.cmd" "@echo off`r`nset /p line=`r`n>`"%~dp0typed.txt`" echo(%line%" -Encoding ascii
$read = "$work\read.cmd"

$terminal = Invoke-RestMethod https://api.github.com/repos/microsoft/terminal/releases/latest
$asset = $terminal.assets | Where-Object { $_.name -match '_x64\.zip$' } | Select-Object -First 1
Invoke-WebRequest $asset.browser_download_url -OutFile "$work/terminal.zip"
Expand-Archive "$work/terminal.zip" "$work/terminal" -Force
$windowsTerminal = (Get-ChildItem "$work/terminal" -Recurse -Filter WindowsTerminal.exe | Select-Object -First 1).FullName

$failed = @()
foreach ($t in @(
    @{ name = 'Console window'; program = 'cmd.exe'; exe = "$env:SystemRoot\System32\conhost.exe"; arguments = "cmd.exe /c `"$read`"" },
    @{ name = 'Git Bash (mintty)'; program = 'mintty.exe'; exe = 'C:\Program Files\Git\usr\bin\mintty.exe'; arguments = "-e cmd.exe /c `"$read`"" },
    @{ name = 'Windows Terminal'; program = 'windowsterminal.exe'; exe = $windowsTerminal; arguments = "cmd.exe /c `"$read`"" }
)) {
    Remove-Item "$work/typed.txt" -ErrorAction SilentlyContinue
    $env:HANASU_TERMINAL = $t.program
    $env:HANASU_TYPED = "$work\typed.txt"
    $process = Start-Process $t.exe $t.arguments -PassThru
    cargo test --locked --jobs 2 pastes_one_line_into_a_real_terminal -- --ignored --nocapture
    if ($LASTEXITCODE) { $failed += $t.name; "FAILED: $($t.name)" } else { "ok: $($t.name)" }
    if (!$process.HasExited) { Stop-Process $process -Force -ErrorAction SilentlyContinue }
    Get-Process WindowsTerminal, OpenConsole, mintty -ErrorAction SilentlyContinue | Stop-Process -Force
}
if ($failed) { throw "Pasting failed in: $($failed -join ', ')" }
