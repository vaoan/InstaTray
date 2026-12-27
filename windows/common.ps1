# Shared by install.ps1 and uninstall.ps1: build.sh glues header.cmd + this file + the script into one .cmd, so this
# part runs first, in the same scope (never opened on its own).

# Messages in the app's language (Ajustes → Idioma): the "language" setting, else Windows' display language
# (Spanish only if it is Spanish), as back/shared/src/lang.rs decides it (english_for, system_language).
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

# Closes the running copy: the back (InstaTray.exe) and its window (InstaTrayWindow.exe), then waits a moment (a
# stopped program's file can stay locked for a moment).
function Stop-InstaTray {
    Get-Process -Name 'InstaTray', 'InstaTrayWindow' -ErrorAction SilentlyContinue | Stop-Process -Force
    # One-time cleanup from 2026-12-26 (the window was Java until then): an older version's javaw running the jar
    Get-CimInstance Win32_Process -Filter "Name = 'javaw.exe'" -ErrorAction SilentlyContinue |
        Where-Object { $_.CommandLine -like '*InstaTray.jar*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
    Start-Sleep -Seconds 1
}

