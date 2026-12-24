# Makes the MSIX package for the Microsoft Store, unsigned: the Store signs it.
#   packaging/pack.ps1 -Exe target/x86_64-pc-windows-msvc/release/macwin.exe -Arch x64 -Out store-MacWin-x64.msix
# identity.json holds the values of Partner Center > Product management > Product Identity.
param([string]$Exe, [string]$Arch, [string]$Out, [string]$Identity = "$PSScriptRoot/identity.json")
$ErrorActionPreference = "Stop"
$id = Get-Content $Identity -Raw | ConvertFrom-Json
if (-not ($id.name -and $id.publisher -and $id.publisherName)) {
  Write-Host "::warning::packaging/identity.json is not filled in yet: no Store package"
  exit 0
}
$version = (Select-String '^version = "(.+)"' "$PSScriptRoot/../Cargo.toml" | Select-Object -First 1).Matches.Groups[1].Value
$bin = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" | Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
$bin = $bin.DirectoryName

$dir = Join-Path ([IO.Path]::GetTempPath()) "macwin-msix-$Arch"
Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory "$dir/files/Assets" | Out-Null
Copy-Item $Exe "$dir/files/macwin.exe"
Copy-Item "$PSScriptRoot/Assets/*.png" "$dir/files/Assets"
foreach ($f in "LICENSE", "THIRD-PARTY-LICENSES.txt", "assets/fonts/Inter-LICENSE.txt") { Copy-Item "$PSScriptRoot/../$f" "$dir/files" }

$values = @{ NAME = $id.name; PUBLISHER = $id.publisher; PUBLISHERNAME = $id.publisherName; DISPLAYNAME = $id.displayName; VERSION = $version; ARCH = $Arch }
$xml = Get-Content "$PSScriptRoot/AppxManifest.xml" -Raw
foreach ($k in $values.Keys) { $xml = $xml.Replace("@$k@", [Security.SecurityElement]::Escape($values[$k])) }
[IO.File]::WriteAllText("$dir/files/AppxManifest.xml", $xml)

# Index of the logo sizes.
& "$bin/makepri.exe" createconfig /cf "$dir/pri.xml" /dq en-US /o | Out-Null
& "$bin/makepri.exe" new /pr "$dir/files" /cf "$dir/pri.xml" /mn "$dir/files/AppxManifest.xml" /of "$dir/files/resources.pri" /o | Out-Null
if ($LASTEXITCODE) { throw "makepri failed" }
& "$bin/makeappx.exe" pack /d "$dir/files" /p $Out /o
if ($LASTEXITCODE) { throw "makeappx failed" }
