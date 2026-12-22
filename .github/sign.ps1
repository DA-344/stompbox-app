# Signs a file with the certificate whose thumbprint is in SIGN_CERT, which Windows has to have already.
# The private keys of real ones never leave their owner's card or cloud, so there's no file to keep as a secret.
param([Parameter(Mandatory)][string]$File)
$ErrorActionPreference = "Stop"

$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\signtool.exe" | Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $signtool) { throw "signtool.exe isn't here. It comes with the Windows SDK, or alone in the NuGet package Microsoft.Windows.SDK.BuildTools." }

# With a timestamp it stays valid after the certificate ends.
& $signtool.FullName sign /sha1 $env:SIGN_CERT /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 /d Stompbox $File
if ($LASTEXITCODE) { throw "$File isn't signed" }
