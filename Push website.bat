@echo off
title Push only the website to GitHub
cd /d "%~dp0"
set "BASH="
for /f "delims=" %%G in ('where git 2^>nul') do if not defined BASH if exist "%%~dpG..\bin\bash.exe" set "BASH=%%~dpG..\bin\bash.exe"
if not defined BASH if exist "%ProgramFiles%\Git\bin\bash.exe" set "BASH=%ProgramFiles%\Git\bin\bash.exe"
if not defined BASH if exist "%LocalAppData%\Programs\Git\bin\bash.exe" set "BASH=%LocalAppData%\Programs\Git\bin\bash.exe"
rem The brackets make Windows read all of this first, because the upload can replace this file.
(
    if not exist "tools\update-github.sh" (
        echo Extract the whole zip file first, then open "Push website.bat" in the extracted folder.
    ) else if not defined BASH (
        echo Git is missing. Install it from https://git-scm.com/download/win, then open this file again.
    ) else (
        "%BASH%" tools/update-github.sh website
    )
    echo.
    pause
    exit /b
)
