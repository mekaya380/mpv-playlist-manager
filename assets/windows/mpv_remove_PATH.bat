@echo off
setlocal

set "APP_DIR=%~dp0"
set "APP_DIR=%APP_DIR:~0,-1%"

echo Removing "%APP_DIR%" from User PATH...

powershell -NoProfile -Command "$target = '%APP_DIR%'.TrimEnd('\'); $list = [System.Collections.ArrayList]([Environment]::GetEnvironmentVariable('Path', 'User') -split ';'); $removed = $false; foreach ($item in @($list)) { if ($item -eq '') { $list.Remove($item) } elseif ($item.TrimEnd('\') -ieq $target) { $list.Remove($item); $removed = $true } }; if ($removed) { [Environment]::SetEnvironmentVariable('Path', ($list -join ';'), 'User'); Write-Host '[SUCCESS] Removed from User PATH.' } else { Write-Host '[INFO] Folder was not found in User PATH.' }"

echo.
pause

