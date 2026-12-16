@echo off
setlocal
cd /d "%~dp0"
if not defined PORT set "PORT=4173"
set "URL=http://localhost:%PORT%"
curl.exe --silent --fail --max-time 2 "%URL%/api/pair" >nul
if not errorlevel 1 goto open
where.exe cargo.exe >nul 2>nul
if not errorlevel 1 (
  cargo.exe build --release --locked --target-dir target
  if errorlevel 1 goto failed
)
if not exist "target\release\jonglage.exe" goto failed
start "Jonglage - close to stop" /min "target\release\jonglage.exe"
for /l %%i in (1,1,12) do (
  timeout /t 1 /nobreak >nul
  curl.exe --silent --fail --max-time 1 "%URL%/api/pair" >nul
  if not errorlevel 1 goto open
)
:failed
echo Jonglage could not start. Check the Rust build above and make sure port %PORT% is free.
pause
exit /b 1
:open
start "" "%URL%/"
