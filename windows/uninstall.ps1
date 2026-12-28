# Removes InstaTray from Windows: closes the app and deletes the program, its tools and the shortcuts.
# build.sh puts this script inside "Uninstall InstaTray.cmd" (double-click), after common.ps1 (Msg, Say, $app,
# Stop-InstaTray…): it is never opened as a .ps1.
# Videos and cookies are not touched. The settings (%APPDATA%\InstaTray) stay too, in case the app comes back.
# Python, ffmpeg and deno stay installed (other apps may use them): remove them with "winget uninstall".
Stop-InstaTray
foreach ($lnk in @($menuShortcut, $startupShortcut)) {
    if (Test-Path $lnk) { Remove-Item $lnk }
}
if (Test-Path $app) { Remove-Item $app -Recurse -Force }
Say (Msg 'desinstalado. Tus videos siguen en su carpeta.' 'uninstalled. Your videos are still in their folder.')
Wait-Enter
