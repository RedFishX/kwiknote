# Crée kwiknote.msix à partir de kwiknote.exe. À lancer sous Windows, avec le SDK Windows.
param([Parameter(Mandatory)][string]$Exe, [string]$Sortie = "kwiknote.msix")
$ErrorActionPreference = "Stop"

$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
$outils = $sdk.DirectoryName
function Verifier { if ($LASTEXITCODE -ne 0) { throw "Échec de l'outil Windows (code $LASTEXITCODE)" } }

$temp = Join-Path ([IO.Path]::GetTempPath()) "kwiknote-$([guid]::NewGuid())"
$paquet = New-Item -ItemType Directory "$temp\paquet"
Copy-Item $Exe "$paquet\kwiknote.exe"
Copy-Item "$PSScriptRoot\AppxManifest.xml" $paquet
Copy-Item "$PSScriptRoot\images" $paquet -Recurse

# Index des images par taille. Sans découpage : un seul paquet contient tout.
& "$outils\makepri.exe" createconfig /cf "$temp\pri.xml" /dq en-US /o; Verifier
[xml]$config = Get-Content "$temp\pri.xml"
$decoupage = $config.resources.SelectSingleNode("packaging")
if ($decoupage) { [void]$config.resources.RemoveChild($decoupage) }
$config.Save("$temp\pri.xml")
& "$outils\makepri.exe" new /pr $paquet /cf "$temp\pri.xml" /mn "$paquet\AppxManifest.xml" /of "$paquet\resources.pri" /o; Verifier

& "$outils\makeappx.exe" pack /d $paquet /p $Sortie /o; Verifier
Remove-Item $temp -Recurse
