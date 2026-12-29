# InstaTray for Windows: installs what the app needs and creates the Start menu shortcut.
# build.sh puts this script inside "Install InstaTray.cmd" (double-click), after common.ps1 (Msg, Say, $app, the
# file names, Stop-InstaTray…): it is never opened as a .ps1. It can be opened again: it updates what is already there.
#   Python 3, ffmpeg and deno with winget; yt-dlp and gallery-dl in the app's own Python
#   environment (%LOCALAPPDATA%\InstaTray\tools), which is where the app looks for them.
$ErrorActionPreference = 'Stop'
# INSTATRAY_CMD: the .cmd that was opened (set by its first lines); the app and the icon are in "files", next to it
$here = Join-Path (Split-Path -Parent $env:INSTATRAY_CMD) 'files'
$venv = Join-Path $app 'tools'

function Quit($code) { Wait-Enter; exit $code }

# Check-Native 'Spanish' 'English': after a program (not a cmdlet: those stop the script by themselves), says what
# failed and quits when it ended with an error
function Check-Native($es, $en) {
    if ($LASTEXITCODE -ne 0) {
        Say ((Msg $es $en) + " ($LASTEXITCODE)")
        Quit 1
    }
}

# winget's "already installed" and "no newer version" (0x8A150061, 0x8A15002B) are not failures
$wingetAlreadyThere = @(-1978335135, -1978335189)
# The winget command line and the ids below = back/app's platform.rs (winget_cmd, winget_id): keep them in sync
function Winget-Install($id) {
    winget install --id $id -e --silent --disable-interactivity --accept-source-agreements `
        --accept-package-agreements | Out-Host
    if ($wingetAlreadyThere -contains $LASTEXITCODE) { $global:LASTEXITCODE = 0 }
    Check-Native "No se pudo instalar $id con winget." "Could not install $id with winget."
}

function Refresh-Path {
    $env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' +
        [Environment]::GetEnvironmentVariable('Path', 'User')
}

if (-not (Test-Path (Join-Path $here $backExe))) {
    # opened from inside the zip: Windows only extracts the file that was double-clicked
    Say (Msg ('Primero descomprime el zip: clic derecho sobre el .zip, "Extraer todo", y abre el instalador desde ' +
            'la carpeta extraída.') `
        'Unzip first: right-click the .zip, "Extract All", then open the installer from the extracted folder.')
    Quit 1
}

if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
    Say (Msg ('Falta winget ("Instalador de aplicación" de Microsoft Store). Instálalo y vuelve a abrir este ' +
            'instalador.') `
        'winget is missing ("App Installer" from the Microsoft Store). Install it and open this installer again.')
    Start-Process 'ms-windows-store://pdp/?productid=9NBLGGH4NNS1'
    Quit 1
}
New-Item -ItemType Directory -Force -Path $app | Out-Null

# ---- Python (only to create the environment of yt-dlp and gallery-dl; never the Microsoft Store alias)
# The oldest Python yt-dlp still runs on: 3.10 (= back/app's platform.rs python_candidates)
$pythonMinMinor = 10
function Find-Python {
    foreach ($base in @("$env:LOCALAPPDATA\Programs\Python", "$env:ProgramFiles")) {
        # Any Python 3.10 or newer, newest first (a fixed list of versions stops finding the next release)
        $dirs = Get-ChildItem $base -Directory -Filter 'Python3*' -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -match '^Python3(\d+)$' -and [int]$Matches[1] -ge $pythonMinMinor } |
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
    & $python -m venv $venv
    Check-Native 'No se pudo crear el entorno de Python.' 'Could not create the Python environment.'
}
Say (Msg 'Instalando o actualizando yt-dlp y gallery-dl…' 'Installing or updating yt-dlp and gallery-dl…')
# = back/app's platform.rs pip_install (yt-dlp[default]: the extra brings yt-dlp-ejs, YouTube's challenge solver)
& $venvPython -m pip install --disable-pip-version-check --quiet --upgrade 'yt-dlp[default]' gallery-dl
Check-Native 'No se pudieron instalar yt-dlp y gallery-dl.' 'Could not install yt-dlp and gallery-dl.'

# ---- ffmpeg and deno
$links = Join-Path $env:LOCALAPPDATA 'Microsoft\WinGet\Links'
# Without permission to create links, winget adds each tool's folder to the user's PATH: it has to be read again
Refresh-Path
foreach ($tool in @(@{ name = 'ffmpeg'; id = 'Gyan.FFmpeg' }, @{ name = 'deno'; id = 'DenoLand.Deno' })) {
    $there = (Get-Command $tool.name -ErrorAction SilentlyContinue) -or
        (Test-Path (Join-Path $links "$($tool.name).exe"))
    if (-not $there) {
        Say (Msg "Instalando $($tool.name)…" "Installing $($tool.name)…")
        Winget-Install $tool.id
        Refresh-Path
    }
}

# ---- the app and its shortcut
Say (Msg 'Copiando InstaTray…' 'Copying InstaTray…')
Stop-InstaTray
# the back starts the window next to itself; the uninstaller stays with them (the zip is usually gone by the day
# it is wanted)
foreach ($file in @($backExe, $windowExe, $iconFile, $uninstaller)) {
    Copy-Item (Join-Path $here $file) $app -Force
}
# One-time cleanup from 2026-12-26: what older versions left, the Java window and the Java the back started it with
# (remove it, and common.ps1's, once no Java version is left to update)
foreach ($old in @('InstaTray.jar', 'java.txt')) {
    $p = Join-Path $app $old
    if (Test-Path $p) { Remove-Item $p -Force }
}
$exe = Join-Path $app $backExe

$shell = New-Object -ComObject WScript.Shell
function Make-Shortcut($path) {
    $s = $shell.CreateShortcut($path)
    $s.TargetPath = $exe
    # CreateShortcut opens a shortcut that is already there: the Java version's had "-jar …InstaTray.jar", which
    # stayed and made Ajustes say the login entry opened another copy
    $s.Arguments = ''
    $s.WorkingDirectory = $app
    $s.IconLocation = Join-Path $app $iconFile
    $s.Description = Msg 'InstaTray: descarga los videos que copias' 'InstaTray: downloads the videos you copy'
    $s.Save()
}
Make-Shortcut $menuShortcut
$answer = Read-Host (Msg '¿Abrir InstaTray al iniciar Windows? (s/n)' 'Open InstaTray when Windows starts? (y/n)')
if ($answer -match '^[sSyY]') {
    Make-Shortcut $startupShortcut
} elseif (Test-Path $startupShortcut) {
    Remove-Item $startupShortcut
}

Say (Msg 'Listo. InstaTray queda en el área de notificación (junto al reloj; si no lo ves, mira en la flecha ^).' `
    'Done. InstaTray is in the notification area (next to the clock; if you do not see it, look under the ^ arrow).')
Start-Process $exe -WorkingDirectory $app
Start-Sleep -Seconds 2
