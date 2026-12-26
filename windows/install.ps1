# InstaTray for Windows: installs what the app needs and creates the Start menu shortcut.
# build.sh puts this script inside "Install InstaTray.cmd" (double-click), which runs it: it is never opened as a
# .ps1. It can be opened again: it updates what is already there.
#   Java 21+ (Temurin), Python 3, ffmpeg and deno with winget; yt-dlp and gallery-dl in the app's own Python
#   environment (%LOCALAPPDATA%\InstaTray\tools), which is where the app looks for them.
$ErrorActionPreference = 'Stop'
# INSTATRAY_CMD: the .cmd that was opened (set by its first lines); the app and the icon are in "files", next to it
$here = Join-Path (Split-Path -Parent $env:INSTATRAY_CMD) 'files'
$app = Join-Path $env:LOCALAPPDATA 'InstaTray'
$venv = Join-Path $app 'tools'

# Messages in the app's language (Ajustes → Idioma): the "language" setting, else Windows' display language
# (Spanish only if it is Spanish), like Lang.Choice in the app.
function Lang-English {
    $f = Join-Path $env:APPDATA 'InstaTray\settings.properties'
    if (Test-Path $f) {
        $line = Get-Content $f -ErrorAction SilentlyContinue | Where-Object { $_ -match '^language=' } | Select-Object -Last 1
        if ($line -match '^language=en') { return $true }
        if ($line -match '^language=es') { return $false }
    }
    return (Get-UICulture).TwoLetterISOLanguageName -ne 'es'
}
$english = Lang-English
# Msg 'Spanish text' 'English text'
function Msg($es, $en) { if ($english) { $en } else { $es } }

function Say($text) { Write-Host "InstaTray: $text" }
function Quit($code) { Read-Host (Msg 'Pulsa Enter para cerrar' 'Press Enter to close') | Out-Null; exit $code }

function Winget-Install($id) {
    winget install --id $id -e --silent --disable-interactivity --accept-source-agreements --accept-package-agreements | Out-Host
}

function Refresh-Path {
    $env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('Path', 'User')
}

if (-not (Test-Path (Join-Path $here 'InstaTray.exe'))) {
    # opened from inside the zip: Windows only extracts the file that was double-clicked
    Say (Msg 'Primero descomprime el zip: clic derecho sobre el .zip, "Extraer todo", y abre el instalador desde la carpeta extraída.' `
        'Unzip first: right-click the .zip, "Extract All", then open the installer from the extracted folder.')
    Quit 1
}

if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
    Say (Msg 'Falta winget ("Instalador de aplicación" de Microsoft Store). Instálalo y vuelve a abrir este instalador.' `
        'winget is missing ("App Installer" from the Microsoft Store). Install it and open this installer again.')
    Start-Process 'ms-windows-store://pdp/?productid=9NBLGGH4NNS1'
    Quit 1
}

# ---- Java 21 or newer (javaw.exe: no console window)
function Java-Major($javaw) {
    $java = Join-Path (Split-Path $javaw) 'java.exe'
    if (-not (Test-Path $java)) { return 0 }
    # java prints its version on stderr: with 'Stop', Windows PowerShell 5.1 turns that line into a terminating error
    $ErrorActionPreference = 'Continue'
    $out = (& $java -version 2>&1 | Out-String)
    if ($out -match 'version "(\d+)') { return [int]$Matches[1] }
    return 0
}
function Find-Javaw {
    $found = @()
    $cmd = Get-Command javaw -ErrorAction SilentlyContinue
    if ($cmd) { $found += $cmd.Source }
    foreach ($root in @("$env:ProgramFiles\Eclipse Adoptium", "$env:ProgramFiles\Microsoft", "$env:ProgramFiles\Java")) {
        if (Test-Path $root) {
            $found += Get-ChildItem $root -Recurse -Filter javaw.exe -ErrorAction SilentlyContinue | Sort-Object FullName -Descending | ForEach-Object { $_.FullName }
        }
    }
    foreach ($j in $found) { if ((Java-Major $j) -ge 21) { return $j } }
    return $null
}
$javaw = Find-Javaw
if (-not $javaw) {
    Say (Msg 'Instalando Java…' 'Installing Java…')
    Winget-Install 'EclipseAdoptium.Temurin.21.JRE'
    Refresh-Path
    $javaw = Find-Javaw
}
if (-not $javaw) {
    Say (Msg 'No se pudo instalar Java 21. Instálalo a mano (Temurin 21) y vuelve a abrir este instalador.' `
        'Could not install Java 21. Install it by hand (Temurin 21) and open this installer again.')
    Quit 1
}

# ---- Python (only to create the environment of yt-dlp and gallery-dl; never the Microsoft Store alias)
function Find-Python {
    foreach ($base in @("$env:LOCALAPPDATA\Programs\Python", "$env:ProgramFiles")) {
        # Any Python 3.9 or newer, newest first (a fixed list of versions stops finding the next release)
        $dirs = Get-ChildItem $base -Directory -Filter 'Python3*' -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -match '^Python3(\d+)$' -and [int]$Matches[1] -ge 9 } |
            Sort-Object { [int]($_.Name -replace '^Python3', '') } -Descending
        foreach ($dir in $dirs) {
            $p = Join-Path $dir.FullName 'python.exe'
            if (Test-Path $p) { return $p }
        }
    }
    return $null
}
$venvPython = Join-Path $venv 'Scripts\python.exe'
if (-not (Test-Path $venvPython)) {
    $python = Find-Python
    if (-not $python) {
        Say (Msg 'Instalando Python…' 'Installing Python…')
        Winget-Install 'Python.Python.3.12'
        $python = Find-Python
    }
    if (-not $python) {
        Say (Msg 'No se pudo instalar Python 3. Instálalo a mano y vuelve a abrir este instalador.' `
            'Could not install Python 3. Install it by hand and open this installer again.')
        Quit 1
    }
    Say (Msg 'Preparando yt-dlp y gallery-dl…' 'Setting up yt-dlp and gallery-dl…')
    New-Item -ItemType Directory -Force -Path $app | Out-Null
    & $python -m venv $venv
}
Say (Msg 'Instalando o actualizando yt-dlp y gallery-dl…' 'Installing or updating yt-dlp and gallery-dl…')
& $venvPython -m pip install --disable-pip-version-check --quiet --upgrade 'yt-dlp[default]' gallery-dl

# ---- ffmpeg and deno
$links = Join-Path $env:LOCALAPPDATA 'Microsoft\WinGet\Links'
# Without permission to create links, winget adds each tool's folder to the user's PATH: it has to be read again
Refresh-Path
foreach ($tool in @(@{ name = 'ffmpeg'; id = 'Gyan.FFmpeg' }, @{ name = 'deno'; id = 'DenoLand.Deno' })) {
    $there = (Get-Command $tool.name -ErrorAction SilentlyContinue) -or (Test-Path (Join-Path $links "$($tool.name).exe"))
    if (-not $there) { Say (Msg "Instalando $($tool.name)…" "Installing $($tool.name)…"); Winget-Install $tool.id; Refresh-Path }
}

# ---- the app and its shortcut
Say (Msg 'Copiando InstaTray…' 'Copying InstaTray…')
New-Item -ItemType Directory -Force -Path $app | Out-Null
# the running copy: the back (InstaTray.exe; older versions: javaw with the jar) and its window (javaw)
Get-Process -Name 'InstaTray' -ErrorAction SilentlyContinue | Stop-Process -Force
Get-CimInstance Win32_Process -Filter "Name = 'javaw.exe'" -ErrorAction SilentlyContinue |
    Where-Object { $_.CommandLine -like '*InstaTray.jar*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
Copy-Item (Join-Path $here 'InstaTray.exe') $app -Force
Copy-Item (Join-Path $here 'InstaTray.jar') $app -Force
Copy-Item (Join-Path $here 'InstaTray.ico') $app -Force
$exe = Join-Path $app 'InstaTray.exe'
# the back starts the window with this Java (javaw: no console)
Set-Content -Path (Join-Path $app 'java.txt') -Value $javaw -Encoding UTF8

$shell = New-Object -ComObject WScript.Shell
function Make-Shortcut($path) {
    $s = $shell.CreateShortcut($path)
    $s.TargetPath = $exe
    $s.WorkingDirectory = $app
    $s.IconLocation = Join-Path $app 'InstaTray.ico'
    $s.Description = Msg 'InstaTray: descarga los videos que copias' 'InstaTray: downloads the videos you copy'
    $s.Save()
}
$programs = [Environment]::GetFolderPath('Programs')
Make-Shortcut (Join-Path $programs 'InstaTray.lnk')
$startup = Join-Path ([Environment]::GetFolderPath('Startup')) 'InstaTray.lnk'
$answer = Read-Host (Msg '¿Abrir InstaTray al iniciar Windows? (s/n)' 'Open InstaTray when Windows starts? (y/n)')
if ($answer -match '^[sSyY]') { Make-Shortcut $startup } elseif (Test-Path $startup) { Remove-Item $startup }

Say (Msg 'Listo. InstaTray queda en el área de notificación (junto al reloj; si no lo ves, mira en la flecha ^).' `
    'Done. InstaTray is in the notification area (next to the clock; if you do not see it, look under the ^ arrow).')
Start-Process $exe -WorkingDirectory $app
Start-Sleep -Seconds 2
