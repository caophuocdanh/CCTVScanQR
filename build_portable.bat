@echo off
setlocal enabledelayedexpansion
title Build ScanQR Release ^& Portable

for /f "usebackq delims=" %%i in (`powershell -NoProfile -Command "Get-Date -Format '''v''yy.MM.dd'' build ''HHmm'"`) do set "SCANQR_BUILD_VERSION=%%i"
echo ============================================
echo Building ScanQR: %SCANQR_BUILD_VERSION%
echo ============================================

echo [INFO] Kiem tra va dong scanqr.exe neu dang chay...
taskkill /F /IM scanqr.exe >nul 2>&1
ping -n 2 127.0.0.1 >nul

cargo test --release
if errorlevel 1 (
    echo [ERROR] Tests failed! Build aborted.
    if /I "%~1" neq "--no-pause" pause
    exit /b 1
)

cargo build --release
if errorlevel 1 (
    echo [ERROR] Cargo build --release failed!
    if /I "%~1" neq "--no-pause" pause
    exit /b 1
)

taskkill /F /IM scanqr.exe >nul 2>&1
ping -n 3 127.0.0.1 >nul

set "PORTABLE_DIR=dist\ScanQR_Portable"
set "STAGE_DIR=dist\_stage_pkg"
if exist "%STAGE_DIR%" rmdir /S /Q "%STAGE_DIR%"
mkdir "%STAGE_DIR%"
if not exist "%PORTABLE_DIR%" mkdir "%PORTABLE_DIR%"

copy /Y "target\release\scanqr.exe" "%STAGE_DIR%\scanqr.exe" >nul
echo portable>"%STAGE_DIR%\portable.flag"
echo %SCANQR_BUILD_VERSION%>"%STAGE_DIR%\version.txt"

if exist "hik_data.json" (
    copy /Y "hik_data.json" "%STAGE_DIR%\hik_data.json" >nul
)

copy /Y "%STAGE_DIR%\scanqr.exe" "%PORTABLE_DIR%\scanqr.exe" >nul
copy /Y "%STAGE_DIR%\portable.flag" "%PORTABLE_DIR%\portable.flag" >nul
copy /Y "%STAGE_DIR%\version.txt" "%PORTABLE_DIR%\version.txt" >nul
if exist "%STAGE_DIR%\hik_data.json" (
    if not exist "%PORTABLE_DIR%\hik_data.json" (
        copy /Y "%STAGE_DIR%\hik_data.json" "%PORTABLE_DIR%\hik_data.json" >nul
    )
)

for /f "usebackq delims=" %%z in (`powershell -NoProfile -Command "Get-Date -Format 'yyMMdd_HHmm'"`) do set "ZIP_TS=%%z"
set "ZIP_PATH=dist\ScanQR_Portable_%ZIP_TS%.zip"
powershell -NoProfile -Command "Compress-Archive -Path '%STAGE_DIR%\*' -DestinationPath '%ZIP_PATH%' -Force"
rmdir /S /Q "%STAGE_DIR%"

echo.
echo [SUCCESS] Build hoan tat!
echo - Release EXE : target\release\scanqr.exe
echo - Portable Dir: %PORTABLE_DIR%
echo - Portable ZIP: %ZIP_PATH%
echo - Version     : %SCANQR_BUILD_VERSION%
if /I "%~1" neq "--no-pause" pause
