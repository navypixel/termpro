@echo off
setlocal
REM ============================================================
REM  Term Pro v1 (Rust) - build the portable exe
REM  Needs: Rust (rustup) + Visual Studio C++ Build Tools.
REM  Output: dist\TermPro.exe, dist\TermPro-Diagnostics.exe (portable)
REM          dist\TermPro-Setup.exe (installer)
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

REM The installer carries the two exes above inside it, so it is built last.
echo Building TermPro-Setup.exe ...
cargo build --release --bin termpro-setup --features setup
if errorlevel 1 goto :fail
copy /y "target\release\termpro-setup.exe" "dist\TermPro-Setup.exe" >nul

echo.
echo ============================================================
echo  Done!  In dist:
echo    TermPro.exe, TermPro-Diagnostics.exe  - portable, run from anywhere
echo    TermPro-Setup.exe                     - installer (Start menu, desktop
echo                                            shortcut, Installed apps entry)
echo  Settings are saved next to the exe in TermPro.settings.json.
echo ============================================================
pause
exit /b 0

:fail
echo.
echo  ERROR: build failed - scroll up for details.
pause
exit /b 1
