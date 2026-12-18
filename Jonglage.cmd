@echo off
setlocal
cd /d "%~dp0"
if not defined PORT set "PORT=4173"
set "URL=http://localhost:%PORT%"
curl.exe --silent --fail --max-time 2 "%URL%/api/pair" >nul
if not errorlevel 1 (
  echo The old Jonglage browser server is still running.
  echo Close its minimized console when the session is finished and start Jonglage again.
  pause
  exit /b 1
)
where.exe cargo.exe >nul 2>nul
if not errorlevel 1 (
  cargo.exe build --release --locked --target-dir target/native
  if errorlevel 1 goto failed
)
if not exist "target\native\release\jonglage.exe" goto failed
if not exist "target\release" mkdir "target\release"
rem Keep the exact application path covered by the existing Windows phone rule.
copy /b /y "target\native\release\jonglage.exe" "target\release\jonglage.exe" >nul
if errorlevel 1 goto failed
rem The GUI must inherit a normal show state. Detach just its console in Rust.
start "Jonglage" /b "target\release\jonglage.exe" --launcher %*
exit /b
:failed
echo Cannot start Jonglage. Close any running copy and check the Rust build above.
pause
exit /b 1
