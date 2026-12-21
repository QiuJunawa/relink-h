@echo off
setlocal
rem Relink-H launcher for horizon-moded.exe (passes prepared 26.3 resources)
set "HERE=%~dp0"
set "RES=D:\relink-h-work\hz-latest\.local\horizon-client\26.3"
if not exist "%RES%\horizon-resources.json" (
  echo [Relink-H] Horizon prepared resources not found:
  echo   %RES%
  echo Run horizon-prepare --prepare or pass --resources.
  pause
  exit /b 1
)
if not exist "%HERE%sounds-assets\horizon-mod.toml" (
  echo [Relink-H] Sounds assets package missing:
  echo   %HERE%sounds-assets
  pause
  exit /b 1
)
cd /d "%HERE%"
start "" "%HERE%horizon-moded.exe" --resources "%RES%" --dev-mod "%HERE%sounds-assets" %*
exit /b 0
