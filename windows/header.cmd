@echo off
rem InstaTray: just double-click this file. After the marker line below it is a PowerShell script;
rem the next lines run it (read as UTF-8, so the accents survive).
set "INSTATRAY_CMD=%~f0"
powershell -NoProfile -ExecutionPolicy Bypass -Command "$t = [IO.File]::ReadAllText($env:INSTATRAY_CMD, [Text.Encoding]::UTF8); $m = '#POWER' + 'SHELL#'; & ([scriptblock]::Create($t.Substring($t.IndexOf($m) + $m.Length)))"
exit /b %errorlevel%
#POWERSHELL#
