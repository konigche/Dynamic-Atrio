# Dynamic Atrio: avisos de Windows (WhatsApp, Telegram...) en la isla.
#
# Deja poni.exe en %LOCALAPPDATA%\Programs\DynamicAtrio (donde lo pone el instalador)
# y registra para esa carpeta el paquete con ubicacion externa (installer/sparse),
# que le da a la isla la identidad que Windows pide para leer avisos. No instala
# nada mas ni cambia como arranca: el valor Run, las carpetas y los datos son los
# mismos. Se corre otra vez con cada version nueva de la isla (la copia y la abre).
#
#   activar-avisos.cmd                (doble clic; usa el DynamicAtrio-*.exe mas nuevo de esta carpeta)
#   powershell -File avisos-windows.ps1 -Exe C:\ruta\DynamicAtrio-0.9.0.exe
#   powershell -File avisos-windows.ps1 -Quitar
#   powershell -File avisos-windows.ps1 -Registrar C:\carpeta\de\poni.exe
#                                     (lo corre el instalador: solo el certificado y el registro,
#                                      sin copiar, cerrar ni abrir la isla; sale con 1 si no pudo)
#
# Junto a este archivo: DynamicAtrio-avisos.msix y DynamicAtrio-avisos.cer
# (docs/avisos-windows.md dice como se hacen y se firman).
param(
    [string]$Exe,
    [switch]$Quitar,
    [string]$Registrar
)

$ErrorActionPreference = "Stop"
# Abierto desde PowerShell 7 (o desde un programa que se abrio con el), Windows PowerShell
# hereda sus rutas de modulos y carga los que no son suyos: Appx o Cert: dejan de funcionar.
if ($PSVersionTable.PSVersion.Major -le 5) {
    # Solo texto: Join-Path ya cargaria un modulo con las rutas heredadas.
    $env:PSModulePath = [Environment]::GetFolderPath("MyDocuments") + "\WindowsPowerShell\Modules;" +
        $env:ProgramFiles + "\WindowsPowerShell\Modules;" + $env:SystemRoot + "\System32\WindowsPowerShell\v1.0\Modules"
}
$Name = "RAStudio.DynamicAtrio"
$Here = $PSScriptRoot
$Dir = if ($Registrar) { $Registrar.TrimEnd('\') } else { Join-Path $env:LOCALAPPDATA "Programs\DynamicAtrio" }
$Target = Join-Path $Dir "poni.exe"
$Msix = Join-Path $Here "DynamicAtrio-avisos.msix"
$Cer = Join-Path $Here "DynamicAtrio-avisos.cer"

function Say([string]$text) { Write-Host $text }

# Cierra la isla como lo hace el instalador: le pide cerrar y, si no, la termina.
function Stop-Island {
    Add-Type -Namespace Atrio -Name Win -MemberDefinition @"
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
[DllImport("user32.dll")] public static extern IntPtr SendMessageTimeout(IntPtr h, uint msg, IntPtr w, IntPtr l, uint flags, uint ms, out IntPtr res);
"@ -ErrorAction SilentlyContinue
    $h = [Atrio.Win]::FindWindow("DynamicAtrio.Island", $null)
    if ($h -ne [IntPtr]::Zero) {
        $r = [IntPtr]::Zero
        [void][Atrio.Win]::SendMessageTimeout($h, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero, 2, 2000, [ref]$r)
        for ($i = 0; $i -lt 30 -and [Atrio.Win]::FindWindow("DynamicAtrio.Island", $null) -ne [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 100 }
    }
    Get-Process | Where-Object { $_.Name -eq "poni" -or $_.Name -like "DynamicAtrio-*" } | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 300
}

function Remove-Identity {
    $old = Get-AppxPackage -Name $Name -ErrorAction SilentlyContinue
    if ($old) { $old | Remove-AppxPackage }
}

if ($Quitar) {
    Stop-Island
    Remove-Identity
    if (Test-Path $Target) { Start-Process $Target }
    Say "Listo: la isla ya no lee los avisos de Windows."
    exit 0
}

if ([Environment]::OSVersion.Version.Build -lt 19041) { throw "Hace falta Windows 10 versión 2004 o más nueva." }
foreach ($f in @($Msix, $Cer)) { if (-not (Test-Path $f)) { throw "Falta $(Split-Path -Leaf $f) junto a este archivo." } }

# La isla a copiar: la que se indico, la mas nueva de esta carpeta, o la que ya esta instalada.
if (-not $Exe) {
    $found = Get-ChildItem -Path $Here -Filter "DynamicAtrio-*.exe" -ErrorAction SilentlyContinue |
        Sort-Object { try { [version]($_.BaseName -replace '^DynamicAtrio-', '' -replace '[^0-9.].*$', '') } catch { [version]"0.0" } }, LastWriteTime |
        Select-Object -Last 1
    if ($found) { $Exe = $found.FullName }
}
if (-not $Exe -and -not (Test-Path $Target)) { throw "No encontré la isla: pon DynamicAtrio-X.exe junto a este archivo o usa -Exe." }

# El certificado del paquete, para que Windows confie en su firma, y el registro para la carpeta $Dir.
# Con .NET y no con Cert:/Import-Certificate, que dependen de modulos que pueden no cargar.
function Add-Trusted([string]$location) {
    $cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2 $Cer
    $store = New-Object System.Security.Cryptography.X509Certificates.X509Store "TrustedPeople", $location
    $store.Open("ReadWrite")
    try {
        if ($store.Certificates | Where-Object Thumbprint -eq $cert.Thumbprint) { return $false }
        $store.Add($cert)
        return $true
    } finally { $store.Close() }
}

function Register-Identity {
    if (Add-Trusted "CurrentUser") { Say "Certificado de Dynamic Atrio agregado a Personas de confianza." }
    Remove-Identity
    try {
        Add-AppxPackage -Path $Msix -ExternalLocation $Dir
    } catch {
        # Algunas versiones de Windows solo confian en el certificado si esta en el equipo.
        if ("$_" -match "0x800B0109|0x800B010A|trust|confian") {
            Say "Windows pide el certificado para todo el equipo: acepta la pregunta de permisos."
            $c = $Cer -replace "'", "''"
            $cmd = "`$s = New-Object System.Security.Cryptography.X509Certificates.X509Store 'TrustedPeople', 'LocalMachine'; " +
                "`$s.Open('ReadWrite'); `$s.Add((New-Object System.Security.Cryptography.X509Certificates.X509Certificate2 '$c')); `$s.Close()"
            Start-Process powershell -Verb RunAs -Wait -ArgumentList "-NoProfile", "-Command", $cmd
            Add-AppxPackage -Path $Msix -ExternalLocation $Dir
        } else { throw }
    }
}

if ($Registrar) {
    # El instalador ya dejo poni.exe en $Dir y abre la isla al terminar. Lo que pase queda en
    # avisos\registro.txt, para saber por que si algo falla.
    try { Start-Transcript -Path (Join-Path $Here "registro.txt") -Force | Out-Null } catch {}
    $code = 0
    try {
        Register-Identity
        Say "Avisos de Windows listos para $Dir"
    } catch {
        Say "No se activaron los avisos de Windows: $_"
        $code = 1
    }
    try { Stop-Transcript | Out-Null } catch {}
    exit $code
}

Stop-Island
New-Item -ItemType Directory -Force -Path $Dir | Out-Null
if ($Exe -and -not ((Resolve-Path $Exe).Path -ieq $Target)) {
    Copy-Item $Exe $Target -Force
    Say "Isla copiada a $Target"
}

Register-Identity

Start-Process $Target
Say ""
Say "Listo. Abre la pestaña Avisos de la isla y acepta la pregunta de Windows."
Say "Si no ves la pestaña: Ajustes > Pestañas > Avisos."
