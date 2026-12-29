# Shared by install.ps1 and uninstall.ps1: build.sh glues header.cmd + this file + the script into one .cmd, so this
# part runs first, in the same scope (never opened on its own).

# Messages in the app's language (Ajustes → Idioma): the "language" setting, else Windows' display language
# (Spanish only if it is Spanish), as back/shared/src/lang.rs decides it (english_for, system_language).
function Lang-English {
    $f = Join-Path $env:APPDATA 'InstaTray\settings.properties'
    if (Test-Path $f) {
        # the whole value, as common.sh reads it: "en" and "es" only, nothing that merely starts so
        $line = Get-Content $f -ErrorAction SilentlyContinue | Where-Object { $_ -match '^language=' } |
            Select-Object -Last 1
        if ($line -match '^language=(\S*)\s*$') {
            if ($Matches[1] -eq 'en') { return $true }
            if ($Matches[1] -eq 'es') { return $false }
        }
    }
    return (Get-UICulture).TwoLetterISOLanguageName -ne 'es'
}
$english = Lang-English
# Msg 'Spanish text' 'English text'
function Msg($es, $en) { if ($english) { $en } else { $es } }

# Where the app lives, its files, and its two shortcuts (Start menu, and Startup when it opens with Windows). The file
# names are written here only: build.sh reads them from these lines ($name = '…') to name the zip's "files" (the back,
# the window it starts next to itself, the icon, the uninstaller). Keep in sync with back/app: platform.rs
# window_exes (the window's name) and autostart.rs (the back's and the icon's names, the Startup shortcut's).
$app = Join-Path $env:LOCALAPPDATA 'InstaTray'
$backExe = 'InstaTray.exe'
$windowExe = 'InstaTrayWindow.exe'
$iconFile = 'InstaTray.ico'
$uninstaller = 'Uninstall InstaTray.cmd'
$menuShortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'InstaTray.lnk'
$startupShortcut = Join-Path ([Environment]::GetFolderPath('Startup')) 'InstaTray.lnk'

# Say 'text': one line of progress, as "InstaTray: text"
function Say($text) { Write-Host "InstaTray: $text" }

# Keeps the console open until Enter (a double-clicked .cmd closes its window when it ends)
function Wait-Enter { Read-Host (Msg 'Pulsa Enter para cerrar' 'Press Enter to close') | Out-Null }

# Closes the running copy: the back and its window, then waits a moment (a stopped program's file can stay locked
# for a moment).
function Stop-InstaTray {
    $names = @($backExe, $windowExe) | ForEach-Object { [IO.Path]::GetFileNameWithoutExtension($_) }
    Get-Process -Name $names -ErrorAction SilentlyContinue | Stop-Process -Force
    # One-time cleanup from 2026-12-26 (the window was Java until then): an older version's javaw running the jar
    # (remove it, and install.ps1's, once no Java version is left to update)
    Get-CimInstance Win32_Process -Filter "Name = 'javaw.exe'" -ErrorAction SilentlyContinue |
        Where-Object { $_.CommandLine -like '*InstaTray.jar*' } |
        ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
    Start-Sleep -Seconds 1
}

