# Temporary (see .github/workflows/msix-probe.yml).
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$msix = Join-Path $root "installer\sparse\DynamicAtrio-avisos.msix"
$cer = Join-Path $root "installer\sparse\DynamicAtrio-avisos.cer"
$work = Join-Path $env:RUNNER_TEMP "probe"
New-Item -ItemType Directory -Force -Path $work | Out-Null

function Find-SdkTool([string]$name) {
    $bin = "${env:ProgramFiles(x86)}\Windows Kits\10\bin"
    Get-ChildItem -Path $bin -Filter $name -Recurse -ErrorAction SilentlyContinue |
        Where-Object { $_.Directory.Name -eq "x64" -and $_.Directory.Parent.Name -match '^\d+\.\d+\.\d+\.\d+$' } |
        Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1 -ExpandProperty FullName
}
$makeappx = Find-SdkTool "makeappx.exe"
$signtool = Find-SdkTool "signtool.exe"
"makeappx: $makeappx"; "signtool: $signtool"
"PSVersion: $($PSVersionTable.PSVersion)"

function Try-Register([string]$path, [string]$label) {
    "==== register $label"
    $ext = Join-Path $work "ext-$label"
    New-Item -ItemType Directory -Force -Path $ext | Out-Null
    Copy-Item "$env:WINDIR\System32\notepad.exe" (Join-Path $ext "poni.exe") -Force
    try {
        Add-AppxPackage -Path $path -ExternalLocation $ext -ErrorAction Stop
        "OK: registered $label"
        Get-AppxPackage RAStudio.DynamicAtrio | Format-List Name, Version, PackageFullName, InstallLocation | Out-String
        Get-AppxPackage RAStudio.DynamicAtrio | Remove-AppxPackage
    } catch {
        "FAILED: $($_.Exception.Message)"
        if ($_.Exception.Message -match 'ActivityId\s+([0-9a-fA-F-]{36})') {
            Get-AppPackageLog -ActivityID $Matches[1] | Format-List TimeCreated, Id, Message | Out-String -Width 400
        }
    }
}

"==== certificate"
Import-Certificate -FilePath $cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Format-List Subject, Thumbprint | Out-String
"==== signtool verify (committed)"
& $signtool verify /pa /v $msix 2>&1 | Out-String
"==== makeappx unpack (committed)"
& $makeappx unpack /v /o /p $msix /d (Join-Path $work "unpacked") 2>&1 | Out-String
Try-Register $msix "committed"

# The same payload packed by makeappx, unsigned: printed for signing elsewhere.
$layout = Join-Path $work "layout"
New-Item -ItemType Directory -Force -Path (Join-Path $layout "Assets") | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::OpenRead($msix)
foreach ($e in $zip.Entries) {
    if ($e.FullName -in @("AppxManifest.xml") -or $e.FullName -like "Assets/*") {
        [IO.Compression.ZipFileExtensions]::ExtractToFile($e, (Join-Path $layout ($e.FullName -replace '/', '\')), $true)
    }
}
$zip.Dispose()
$unsigned = Join-Path $work "unsigned.msix"
"==== makeappx pack"
& $makeappx pack /v /o /nv /d $layout /p $unsigned 2>&1 | Out-String
"==== UNSIGNED BASE64 BEGIN"
[Convert]::ToBase64String([IO.File]::ReadAllBytes($unsigned)) -split '(.{4000})' | Where-Object { $_ } | ForEach-Object { "B64:$_" }
"==== UNSIGNED BASE64 END"

# Does the makeappx + signtool route register? Throwaway certificate, same subject.
"==== throwaway signing"
$cert = New-SelfSignedCertificate -Type Custom -Subject "CN=RA Studio Dynamic Atrio" -KeyUsage DigitalSignature -FriendlyName "probe" `
    -CertStoreLocation Cert:\CurrentUser\My -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}")
$pfx = Join-Path $work "probe.pfx"
Export-PfxCertificate -Cert $cert -FilePath $pfx -Password (ConvertTo-SecureString -String "probe" -Force -AsPlainText) | Out-Null
$tmpCer = Join-Path $work "probe.cer"
Export-Certificate -Cert $cert -FilePath $tmpCer | Out-Null
Import-Certificate -FilePath $tmpCer -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
$signed = Join-Path $work "signed.msix"
Copy-Item $unsigned $signed
& $signtool sign /fd SHA256 /f $pfx /p probe $signed 2>&1 | Out-String
Try-Register $signed "makeappx-signtool"
