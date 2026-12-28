# Removes InstaTray from Windows: closes the app and deletes the program, its tools and the shortcuts.
# build.sh puts this script inside "Uninstall InstaTray.cmd" (double-click), after common.ps1 (Msg, Say, $app,
# Stop-InstaTray…): it is never opened as a .ps1.
# Videos and cookies are not touched. The settings (%APPDATA%\InstaTray) stay too, in case the app comes back.
# Python, ffmpeg and deno stay installed (other apps may use them): remove them with "winget uninstall".
# Opened from the app's own folder (install.ps1 leaves a copy there): that folder can't be deleted from a file that
# is running inside it, so a copy in the temporary folder goes on from there, in a window of its own.
if ($env:INSTATRAY_CMD -and (Split-Path $env:INSTATRAY_CMD) -eq $app) {
    $copy = Join-Path $env:TEMP $uninstaller
    Copy-Item $env:INSTATRAY_CMD $copy -Force
    Start-Process cmd.exe -ArgumentList '/c', "`"$copy`"" -WorkingDirectory $env:TEMP
    return
}
Stop-InstaTray
foreach ($lnk in @($menuShortcut, $startupShortcut)) {
    if (Test-Path $lnk) { Remove-Item $lnk }
}
if (Test-Path $app) { Remove-Item $app -Recurse -Force }
Say (Msg 'desinstalado. Tus videos siguen en su carpeta.' 'uninstalled. Your videos are still in their folder.')
Wait-Enter
