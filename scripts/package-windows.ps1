# Build Bifold for Windows into dist/: a portable ZIP and, where Inno Setup is
# installed, an installer for one user that needs no administrator.
param([string]$Target = "", [string]$Name = "")
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
if (-not $Target) {
    $arm = $env:PROCESSOR_ARCHITECTURE -eq 'ARM64'
    $Target = if ($arm) { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
}
if (-not $Name) { $Name = if ($Target -like 'aarch64*') { 'arm64' } else { 'x64' } }
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"').Matches[0].Groups[1].Value

# The C runtime goes into the program, so nothing else has to be installed.
# The builder's folder names stay out of it.
$home_ = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$HOME\.cargo" }
$env:CARGO_ENCODED_RUSTFLAGS = @('-Ctarget-feature=+crt-static', "--remap-path-prefix=$pwd=bifold", "--remap-path-prefix=$home_=cargo") -join [char]0x1f
cargo build --release --locked -p bifold --target $Target
if ($LASTEXITCODE) { exit $LASTEXITCODE }

$out = "dist/$Name"
Remove-Item -Recurse -Force $out -ErrorAction Ignore
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item "target/$Target/release/bifold.exe" "$out/Bifold.exe"
Copy-Item LICENSE "$out/LICENSE.txt"
Copy-Item THIRD-PARTY-NOTICES.md $out

$zip = "dist/Bifold-$version-windows-$Name-portable.zip"
$portable = "dist/portable-$Name/Bifold"
Remove-Item -Recurse -Force "dist/portable-$Name", $zip -ErrorAction Ignore
New-Item -ItemType Directory -Force $portable | Out-Null
Copy-Item "$out/*" $portable
Set-Content "$portable/portable.txt" 'While this file is here, Bifold keeps its settings in this folder.'
Compress-Archive $portable $zip
Remove-Item -Recurse -Force "dist/portable-$Name"
$made = @($zip)

$iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($iscc) {
    & $iscc /Qp "/DVersion=$version" "/DArch=$Name" scripts/windows-installer.iss
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    $made += "dist/Bifold-$version-windows-$Name-setup.exe"
} else { Write-Warning 'Inno Setup 6 is not installed, so there is no installer. Get it from https://jrsoftware.org' }
foreach ($f in $made) {
    $hash = (Get-FileHash $f -Algorithm SHA256).Hash.ToLower()
    Set-Content -NoNewline "$f.sha256" "$hash  $(Split-Path -Leaf $f)`n"
    '{0}  {1:N1} MB' -f $f, ((Get-Item $f).Length / 1MB)
}
