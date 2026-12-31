# Packs denlo-mail.exe for the Microsoft Store. The package isn't signed, because
# the Store does that. -Name and -Publisher have to be what Partner Center shows
# under "Product identity"; the test on GitHub uses its own.
# Needs the Windows SDK (makeappx, makepri).
param(
    [string]$Name = 'Dhiva-Labs.DenloMail',
    [string]$Publisher = 'CN=0F69015A-AA5B-431D-970A-165099309E53',
    [Parameter(Mandatory)] [string]$Program,
    [Parameter(Mandatory)] [string]$Out
)
$ErrorActionPreference = 'Stop'

# What a program says must not stop Windows PowerShell; how it ends decides.
function Run([string]$what, [scriptblock]$command) {
    $ErrorActionPreference = 'Continue'
    & $command 2>&1 | ForEach-Object { "$_" }
    if ($LASTEXITCODE) { throw "$what failed" }
}

$root = Resolve-Path (Join-Path $PSScriptRoot '..\..\..')
# The Store takes no package whose version starts with 0, so the first number is
# one higher there: 0.1.0 becomes 1.1.0.0, and 1.0.0 will be 2.0.0.0.
$version = [version](Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$version = "$($version.Major + 1).$($version.Minor).$($version.Build).0"
$sdk = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin' -Directory |
    Where-Object Name -match '^10\.' | Sort-Object { [version]$_.Name } -Descending |
    ForEach-Object { Join-Path $_.FullName 'x64' } |
    Where-Object { Test-Path (Join-Path $_ 'makeappx.exe') } | Select-Object -First 1
if (-not $sdk) { throw 'makeappx.exe not found: install the Windows SDK' }

$stage = Join-Path ([IO.Path]::GetTempPath()) "denlo-mail-msix-$PID"
New-Item -ItemType Directory $stage | Out-Null
try {
    Copy-Item $Program (Join-Path $stage 'denlo-mail.exe')
    Copy-Item (Join-Path $root 'dist\LICENCES.txt') $stage
    Copy-Item -Recurse (Join-Path $PSScriptRoot 'Assets') $stage
    $manifest = (Get-Content (Join-Path $PSScriptRoot 'AppxManifest.xml.in') -Raw).
        Replace('@NAME@', $Name).Replace('@PUBLISHER@', $Publisher).Replace('@VERSION@', $version)
    [IO.File]::WriteAllText((Join-Path $stage 'AppxManifest.xml'), $manifest)
    # So Windows finds the right size of each picture.
    Push-Location $stage
    try {
        Run 'makepri createconfig' { & "$sdk\makepri.exe" createconfig /cf priconfig.xml /dq en-US /o }
        Run 'makepri new' { & "$sdk\makepri.exe" new /pr . /cf priconfig.xml /of resources.pri /o }
        Remove-Item priconfig.xml
    } finally { Pop-Location }
    New-Item -ItemType Directory -Force (Split-Path $Out) | Out-Null
    Run 'makeappx pack' { & "$sdk\makeappx.exe" pack /d $stage /p $Out /o }
} finally {
    Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
}
Write-Host "Package: $Out"
