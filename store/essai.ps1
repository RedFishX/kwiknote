# Essai réel du paquet, sur une machine Windows jetable (GitHub Actions) : certificat
# provisoire, installation, reprise des fiches, lancement avec Windows, désinstallation.
param([Parameter(Mandatory)][string]$Msix)
$ErrorActionPreference = "Stop"
if (-not $env:CI) { throw "À lancer seulement sur une machine jetable." }

Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Ecran {
    public struct Cadre { public int G, H, D, B; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr f, out Cadre c);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr f);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint a, int x, int y, uint d, UIntPtr e);
}
"@
Add-Type -AssemblyName System.Drawing
[void][Ecran]::SetProcessDPIAware()
$script:echecs = 0
function Exiger($vrai, $quoi) { if ($vrai) { Write-Host "OK : $quoi" } else { Write-Host "ÉCHEC : $quoi"; $script:echecs++ } }
function Fenetre { Get-Process kwiknote -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0 | Select-Object -First 1 }
function Attendre($test) { foreach ($i in 1..40) { if (& $test) { return $true }; Start-Sleep -Milliseconds 500 }; $false }
function Cliquer($x, $y) {
    $c = New-Object Ecran+Cadre
    [void][Ecran]::GetWindowRect((Fenetre).MainWindowHandle, [ref]$c)
    # Un nombre négatif part du bas ; un nombre décimal, du centre de la fenêtre.
    $x = if ($x -is [double]) { ($c.G + $c.D) / 2 + $x } else { $c.G + $x }
    $y = if ($y -is [double]) { ($c.H + $c.B) / 2 + $y } elseif ($y -lt 0) { $c.B + $y } else { $c.H + $y }
    [void][Ecran]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 300
    [Ecran]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 100
    [Ecran]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 1200
}

# Fiche laissée par l'exe portable.
$ancien = "$env:APPDATA\KwikNote\kwiknote.db"
New-Item -ItemType Directory (Split-Path $ancien) -Force | Out-Null
$creer = @'
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
db.execute("CREATE TABLE notes (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, tags TEXT NOT NULL, body TEXT NOT NULL, created INTEGER NOT NULL, updated INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0)")
db.execute("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL)")
db.execute("INSERT INTO notes (title, tags, body, created, updated) VALUES ('Fiche portable', 'essai', 'reprise', 1, 1)")
db.commit()
'@
$creer | python - $ancien
$empreinte = (Get-FileHash $ancien).Hash

[xml]$manifeste = Get-Content "$PSScriptRoot\AppxManifest.xml"
$identite = $manifeste.Package.Identity
$certificat = New-SelfSignedCertificate -Type CodeSigningCert -Subject $identite.Publisher -CertStoreLocation Cert:\CurrentUser\My
Export-Certificate -Cert $certificat -FilePath essai.cer | Out-Null
Import-Certificate essai.cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
Copy-Item $Msix essai.msix
$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\signtool.exe" | Select-Object -Last 1
& $signtool sign /fd SHA256 /sha1 $certificat.Thumbprint essai.msix
Exiger ($LASTEXITCODE -eq 0) "signature provisoire"
Add-AppxPackage essai.msix
$app = Get-AppxPackage $identite.Name
Exiger $app "installation ($($app.PackageFullName))"

$raccourci = "shell:AppsFolder\$($app.PackageFamilyName)!KwikNote"
Start-Process $raccourci
Exiger (Attendre { Fenetre }) "la fenêtre s'ouvre"
Start-Sleep 3
$prive = "$env:LOCALAPPDATA\Packages\$($app.PackageFamilyName)\LocalState\kwiknote.db"
Exiger (Test-Path $prive) "les fiches sont dans le dossier réservé à l'app"
$titre = python -c "import sqlite3,sys; print(sqlite3.connect(sys.argv[1]).execute('SELECT title FROM notes').fetchall())" $prive
Exiger ($titre -match "Fiche portable") "la fiche de l'exe portable est reprise"
Exiger ((Get-FileHash $ancien).Hash -eq $empreinte) "la base de l'exe portable est intacte"

$cle = "HKCU:\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData\$($app.PackageFamilyName)\KwikNote"
function Etat { (Get-ItemProperty $cle -ErrorAction SilentlyContinue).State }
[void][Ecran]::SetForegroundWindow((Fenetre).MainWindowHandle)
$avant = Etat
Cliquer 50 -28       # Réglages
Cliquer 185.0 37.0   # Lancer KwikNote avec Windows
$apres = Etat
$zone = New-Object Drawing.Bitmap 1280, 800
$dessin = [Drawing.Graphics]::FromImage($zone)
$dessin.CopyFromScreen(0, 0, 0, 0, $zone.Size)
$petite = New-Object Drawing.Bitmap $zone, 800, 500
$petite.Save("$PWD\essai.jpg", [Drawing.Imaging.ImageFormat]::Jpeg)
Write-Host "CAPTURE:$([Convert]::ToBase64String([IO.File]::ReadAllBytes("$PWD\essai.jpg")))"
Exiger ($apres -eq 2) "le lancement avec Windows s'active (avant : $avant, après : $apres)"
Cliquer 185.0 37.0
Exiger ((Etat) -ne 2) "le lancement avec Windows se désactive"

Get-Process kwiknote | Stop-Process -Force
Remove-AppxPackage $app.PackageFullName
Exiger (-not (Get-AppxPackage $identite.Name)) "désinstallation"
if ($script:echecs) { throw "$script:echecs vérification(s) en échec" }
