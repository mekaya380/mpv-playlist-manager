@echo off
setlocal

set "APP_DIR=%~dp0"
set "APP_DIR=%APP_DIR:~0,-1%"

if not exist "%APP_DIR%\mpv.exe" (
    echo [ERROR] Could not find "mpv.exe" in "%APP_DIR%".
    echo Place this script in the exact same folder as mpv.exe.
    pause
    exit /b 1
)

echo Adding "%APP_DIR%" to User PATH...

powershell -NoProfile -Command "$dir = '%APP_DIR%'.TrimEnd('\'); $list = [System.Collections.ArrayList]([Environment]::GetEnvironmentVariable('Path', 'User') -split ';'); $exists = $false; foreach ($item in @($list)) { if ($item -eq '') { $list.Remove($item) } elseif ($item.TrimEnd('\') -ieq $dir) { $exists = $true } }; if (-not $exists) { [void]$list.Add($dir); [Environment]::SetEnvironmentVariable('Path', ($list -join ';'), 'User'); Write-Host '[SUCCESS] Added to User PATH.' } else { Write-Host '[INFO] Folder is already in User PATH.' }"

echo.

pause
