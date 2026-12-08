@echo off
setlocal
set "ROOT=%~dp0"
if "%MAGPIE_DECK_HOME%"=="" set "MAGPIE_DECK_HOME=%USERPROFILE%\.magpie-deck"

set "STAGE_EXE=%ROOT%apps\desktop-rust\target\release\magpie-deck-stage.exe"
if not exist "%STAGE_EXE%" (
  echo [Magpie Deck] Native desktop binary not found: "%STAGE_EXE%"
  echo [Magpie Deck] Build it first via: cd apps\desktop-rust ^&^& cargo build --release
  exit /b 1
)

powershell -NoProfile -Command "try { $r = Invoke-WebRequest -UseBasicParsing -TimeoutSec 1 http://127.0.0.1:3477/health; if ($r.StatusCode -eq 200) { exit 0 } else { exit 1 } } catch { exit 1 }"
if %errorlevel% neq 0 (
  echo [Magpie Deck] Starting magpie-deckd daemon on 0.0.0.0:3477 ^(MAGPIE_DECK_HOME=%MAGPIE_DECK_HOME%^)...
  start "Magpie Deck Daemon" cmd /c "set MAGPIE_DECK_HOME=%MAGPIE_DECK_HOME%&& node ""%ROOT%scripts\dev-demo.mjs"" --home ""%MAGPIE_DECK_HOME%"" --host 0.0.0.0 --port 3477 --locale zh"
  powershell -NoProfile -Command "for($i=0;$i -lt 15;$i++){ Start-Sleep -Milliseconds 300; try { $r=Invoke-WebRequest -UseBasicParsing -TimeoutSec 1 http://127.0.0.1:3477/health; if($r.StatusCode -eq 200){ exit 0 } } catch {} }; exit 1"
)

echo [Magpie Deck] Launching native desktop Stage + Command Cockpit...
start "Magpie Deck Desktop" "%STAGE_EXE%" --port 3477 --open-cockpit
endlocal
