@echo off
title Update Parapar on GitHub
cd /d "%~dp0"
rem The brackets make Windows read all of this first, because the update can replace this file.
(
    if exist "tools\update-github.ps1" (
        powershell -NoProfile -ExecutionPolicy Bypass -File "tools\update-github.ps1"
    ) else (
        echo Extract the whole zip file first, then open "Update GitHub.bat" in the extracted folder.
    )
    echo.
    pause
    exit /b
)
