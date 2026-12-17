@echo off
setlocal
REM ============================================================
REM  Term Pro v1 (Rust) - build the portable exe
REM  Needs: Rust (rustup) + Visual Studio C++ Build Tools.
REM  Output: dist\TermPro.exe  (copy it anywhere - USB, share, PC)
REM ============================================================
cd /d "%~dp0"

where cargo >nul 2>nul
if errorlevel 1 set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
where cargo >nul 2>nul
if errorlevel 1 (
    echo.
    echo  ERROR: Rust is not installed. Install it with:
    echo      winget install Rustlang.Rustup
    echo.
    pause
    exit /b 1
)

echo Running parser tests ...
cargo test --release --quiet
if errorlevel 1 goto :fail

echo Building TermPro.exe and TermPro-Diagnostics.exe ...
cargo build --release --bins
if errorlevel 1 goto :fail

if not exist dist mkdir dist
copy /y "target\release\termpro.exe" "dist\TermPro.exe" >nul
copy /y "target\release\termpro-diag.exe" "dist\TermPro-Diagnostics.exe" >nul

REM Tauri gives every exe icons\icon.ico - swap in the orange Diagnostics icon.
powershell -NoProfile -ExecutionPolicy Bypass -File "tools\set-exe-icon.ps1" "dist\TermPro-Diagnostics.exe" "icons\diag.ico"
if errorlevel 1 goto :fail

echo.
echo ============================================================
echo  Done!  dist\TermPro.exe and dist\TermPro-Diagnostics.exe are ready.
echo  Portable: settings are saved next to the exe in
echo  TermPro.settings.json. Delete that file to reset.
echo ============================================================
pause
exit /b 0

:fail
echo.
echo  ERROR: build failed - scroll up for details.
pause
exit /b 1
