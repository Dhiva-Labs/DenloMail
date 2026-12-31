# Installs a test copy of the Store package on this Windows computer, starts the
# app from it, takes a picture and sees whether it rests. For a throwaway machine:
# it makes the computer trust a certificate of its own.
param([Parameter(Mandatory)] [string]$Program, [Parameter(Mandatory)] [string]$Picture)
$ErrorActionPreference = 'Stop'
$publisher = 'CN=Denlo Mail test'
$msix = Join-Path $env:TEMP 'denlo-mail-test.msix'
& "$PSScriptRoot\build.ps1" -Name 'DenloMail.Test' -Publisher $publisher -Program $Program -Out $msix

$cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject $publisher -CertStoreLocation Cert:\CurrentUser\My -TextExtension @('2.5.29.19={text}')
$password = ConvertTo-SecureString -String 'test' -Force -AsPlainText
$pfx = Join-Path $env:TEMP 'denlo-mail-test.pfx'
Export-PfxCertificate -Cert $cert -FilePath $pfx -Password $password | Out-Null
Import-PfxCertificate -FilePath $pfx -CertStoreLocation Cert:\LocalMachine\TrustedPeople -Password $password | Out-Null
$signtool = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin\10.*\x64\signtool.exe' | Sort-Object FullName -Descending | Select-Object -First 1
& $signtool sign /fd SHA256 /f $pfx /p test $msix
if ($LASTEXITCODE) { throw 'signing failed' }

Add-AppxPackage $msix
$package = Get-AppxPackage DenloMail.Test
"installed: $($package.PackageFullName)"
Start-Process "shell:AppsFolder\$($package.PackageFamilyName)!DenloMail"
$app = $null
for ($i = 0; $i -lt 40 -and -not $app.MainWindowHandle; $i++) {
    Start-Sleep -Milliseconds 500
    $app = Get-Process denlo-mail -ErrorAction SilentlyContinue
}
if (-not $app) { throw 'the app did not start' }
"window: '$($app.MainWindowTitle)'"
Start-Sleep 4
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
$size = [System.Windows.Forms.SystemInformation]::VirtualScreen
$image = New-Object System.Drawing.Bitmap $size.Width, $size.Height
[System.Drawing.Graphics]::FromImage($image).CopyFromScreen(0, 0, 0, 0, $image.Size)
New-Item -ItemType Directory -Force (Split-Path $Picture) | Out-Null
$image.Save($Picture)

$app.Refresh(); $before = $app.TotalProcessorTime.TotalSeconds
Start-Sleep 10
$app.Refresh(); $used = $app.TotalProcessorTime.TotalSeconds - $before
'at rest: {0:n2} s of processor time in 10 s; memory: {1:n0} MB' -f $used, ($app.PrivateMemorySize64 / 1MB)
if ($app.HasExited) { throw 'the app ended by itself' }
Stop-Process $app
Remove-AppxPackage $package.PackageFullName
if ($used -gt 1) { throw 'the app does not rest' }
