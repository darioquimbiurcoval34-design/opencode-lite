# Instala el binario ya compilado de ocl en %USERPROFILE%\bin
# No necesita runtime: el exe es autocontenido.
$ErrorActionPreference = "Stop"

$Url  = "https://github.com/darioquimbiurcoval34-design/opencode-lite/releases/latest/download/ocl-windows-x86_64.exe"
$Dest = Join-Path $env:USERPROFILE "bin"
$Exe  = Join-Path $Dest "ocl.exe"

if (-not (Test-Path $Dest)) {
    New-Item -ItemType Directory -Path $Dest | Out-Null
}

Write-Host "Descargando ocl..."
Invoke-WebRequest -Uri $Url -OutFile $Exe -UseBasicParsing

Write-Host "Instalado en $Exe"

$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
$InPath = ($env:PATH -split ";") -contains $Dest

if ($InPath) {
    Write-Host "Ya esta en el PATH."
} else {
    Write-Host ""
    Write-Host "Aun no esta en el PATH. Ejecuta esto en PowerShell para anadirlo:"
    Write-Host "  [Environment]::SetEnvironmentVariable('Path', `"$Dest;`" + [Environment]::GetEnvironmentVariable('Path','User'), 'User')"
    Write-Host "Despues abre una terminal nueva."
}

Write-Host ""
Write-Host "Prueba:  ocl --version"
Write-Host "Configura una clave una sola vez:  ocl --connect"
