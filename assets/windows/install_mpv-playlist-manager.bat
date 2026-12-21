@echo off
setlocal

:: ==========================================
:: CONFIGURATION - Edit these 3 lines
:: ==========================================
set "APP_NAME=mpv-playlist-manager"
set "EXE_NAME=mpv-playlist-manager.exe"
:: ==========================================

set "APP_DIR=%~dp0"
set "APP_DIR=%APP_DIR:~0,-1%"
set "EXE_PATH=%APP_DIR%\%EXE_NAME%"
set "SHORTCUT_PATH=%AppData%\Microsoft\Windows\Start Menu\Programs\%APP_NAME%.lnk"
set "UNINSTALL_BAT=%APP_DIR%\uninstall_%APP_NAME%.bat"

if not exist "%EXE_PATH%" (
    echo [ERROR] Could not find "%EXE_PATH%".
    echo Place this script in the same folder as your .exe and check EXE_NAME.
    pause
    exit /b 1
)

echo Registering "%APP_NAME%"...

:: Clean up stale "Open with" references for %EXE_NAME%
reg delete "HKCU\Software\Classes\Applications\%EXE_NAME%" /f >nul 2>&1
powershell -NoProfile -Command "Get-ChildItem 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\*\OpenWithList' -ErrorAction SilentlyContinue | ForEach-Object { $k = $_.PSPath; $_.Property | Where-Object { $_ -ne 'MRUList' -and (Get-ItemPropertyValue $k $_ -ErrorAction SilentlyContinue) -eq $env:EXE_NAME } | ForEach-Object { Remove-ItemProperty -Path $k -Name $_ -ErrorAction SilentlyContinue } }"


:: 1. Create Start Menu Shortcut (enables Start Menu & Windows Search)
powershell -NoProfile -Command "$s=(New-Object -COM WScript.Shell).CreateShortcut('%SHORTCUT_PATH%'); $s.TargetPath='%EXE_PATH%'; $s.WorkingDirectory='%APP_DIR%'; $s.IconLocation='%EXE_PATH%,0'; $s.Save()"

:: 2. Register in App Paths (allows launching via Win+R by typing %EXE_NAME%)
reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths\%EXE_NAME%" /ve /d "%EXE_PATH%" /f >nul
reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths\%EXE_NAME%" /v "Path" /d "%APP_DIR%" /f >nul

:: 3. Generate a clean uninstaller script
> "%UNINSTALL_BAT%" echo @echo off
>> "%UNINSTALL_BAT%" echo set "TARGET_DIR=%APP_DIR%"
>> "%UNINSTALL_BAT%" echo set "TARGET_EXE=%EXE_NAME%"
>> "%UNINSTALL_BAT%" echo del /f /q "%SHORTCUT_PATH%" 2^>nul
>> "%UNINSTALL_BAT%" echo reg delete "HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths\%EXE_NAME%" /f 2^>nul
>> "%UNINSTALL_BAT%" echo reg delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\%APP_NAME%" /f 2^>nul
>> "%UNINSTALL_BAT%" echo reg delete "HKCU\Software\Classes\Applications\%EXE_NAME%" /f 2^>nul
>> "%UNINSTALL_BAT%" echo powershell -NoProfile -Command "$target = $env:TARGET_DIR.TrimEnd('\'); $list = [System.Collections.ArrayList]([Environment]::GetEnvironmentVariable('Path', 'User') -split ';'); foreach ($item in @($list)) { if ($item.TrimEnd('\') -ieq $target -or $item -eq '') { $list.Remove($item) } }; [Environment]::SetEnvironmentVariable('Path', ($list -join ';'), 'User'); [Environment]::SetEnvironmentVariable('MPV_PLAYLIST_MANAGER_BIN', $null, 'User'); Get-ChildItem 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\*\OpenWithList' -ErrorAction SilentlyContinue | ForEach-Object { $k = $_.PSPath; $_.Property | Where-Object { $_ -ne 'MRUList' -and (Get-ItemPropertyValue $k $_ -ErrorAction SilentlyContinue) -eq $env:TARGET_EXE } | ForEach-Object { Remove-ItemProperty -Path $k -Name $_ -ErrorAction SilentlyContinue } }"
>> "%UNINSTALL_BAT%" echo echo "%APP_NAME%" has been unregistered from Windows.
>> "%UNINSTALL_BAT%" echo pause
>> "%UNINSTALL_BAT%" echo del "%%~f0"



:: 4. Register in Settings -> Apps -> Installed apps
reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\%APP_NAME%" /v "DisplayName" /t REG_SZ /d "%APP_NAME%" /f >nul
reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\%APP_NAME%" /v "DisplayIcon" /t REG_SZ /d "%EXE_PATH%" /f >nul
reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\%APP_NAME%" /v "InstallLocation" /t REG_SZ /d "%APP_DIR%" /f >nul
reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\%APP_NAME%" /v "UninstallString" /t REG_SZ /d "\"%UNINSTALL_BAT%\"" /f >nul
reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\%APP_NAME%" /v "NoModify" /t REG_DWORD /d 1 /f >nul
reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\%APP_NAME%" /v "NoRepair" /t REG_DWORD /d 1 /f >nul

:: 5. Add APP_DIR to User PATH (avoids duplicates) and set MPV_PLAYLIST_MANAGER_BIN
powershell -NoProfile -Command "$dir = '%APP_DIR%'; $p = [Environment]::GetEnvironmentVariable('Path', 'User') -split ';'; if ($p -notcontains $dir) { $newP = ($p + $dir | Where-Object { $_ -ne '' }) -join ';'; [Environment]::SetEnvironmentVariable('Path', $newP, 'User') }; [Environment]::SetEnvironmentVariable('MPV_PLAYLIST_MANAGER_BIN', '%EXE_PATH%', 'User')"

echo.
echo [SUCCESS] "%APP_NAME%" is now registered!
echo - Search for "%APP_NAME%" in the Start Menu
echo - Run "%EXE_NAME%" from Win+R, CMD, or PowerShell (restart terminal first)
echo - Env var MPV_PLAYLIST_MANAGER_BIN set to: %EXE_PATH%
echo - Uninstall anytime via Settings ^> Apps ^> Installed apps
pause
