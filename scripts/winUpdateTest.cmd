@echo off
setlocal
pushd "%~dp0.." || exit /b 1
call pnpm.cmd win:update-test
set "result=%errorlevel%"
popd
pause
exit /b %result%
