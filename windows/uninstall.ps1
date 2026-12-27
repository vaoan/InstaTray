# build.sh puts this script inside "Uninstall InstaTray.cmd" (double-click), after common.ps1 (Msg, Stop-InstaTray).
# Removes InstaTray from Windows: closes the app and deletes the program, its tools and the shortcuts.
# Videos and cookies are not touched. The settings (%APPDATA%\InstaTray) stay too, in case the app comes back.
# Python, ffmpeg and deno stay installed (other apps may use them): remove them with "winget uninstall".
$app = Join-Path $env:LOCALAPPDATA 'InstaTray'

Stop-InstaTray
foreach ($lnk in @((Join-Path ([Environment]::GetFolderPath('Programs')) 'InstaTray.lnk'),
                   (Join-Path ([Environment]::GetFolderPath('Startup')) 'InstaTray.lnk'))) {
    if (Test-Path $lnk) { Remove-Item $lnk }
}
if (Test-Path $app) { Remove-Item $app -Recurse -Force }
Write-Host (Msg 'InstaTray: desinstalado. Tus videos siguen en su carpeta.' 'InstaTray: uninstalled. Your videos are still in their folder.')
Read-Host (Msg 'Pulsa Enter para cerrar' 'Press Enter to close') | Out-Null
