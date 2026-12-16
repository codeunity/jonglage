@echo off
setlocal
cd /d "%~dp0"
curl.exe --silent --fail --max-time 2 http://localhost:4173/api/pair >nul
if not errorlevel 1 goto open
if not exist "node_modules\ws\package.json" (
  call npm ci --no-audit --no-fund
  if errorlevel 1 goto failed
)
start "Jonglage - close to stop" /min node.exe server.js
for /l %%i in (1,1,12) do (
  timeout /t 1 /nobreak >nul
  curl.exe --silent --fail --max-time 1 http://localhost:4173/api/pair >nul
  if not errorlevel 1 goto open
)
:failed
echo Jonglage could not start. Check that Node.js is installed and port 4173 is available.
pause
exit /b 1
:open
start "" "http://localhost:4173/"
