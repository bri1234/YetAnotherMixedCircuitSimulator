@echo off
setlocal
rem Resolve examples and output paths relative to this project.
pushd "%~dp0" || exit /b 1
set "gui=target\release\yacs-gui.exe"
if not exist "%gui%" (
    where cargo.exe >nul 2>&1 || (
        echo Install Rust and Cargo to build YetAnotherCircuitSim. 1>&2
        goto failed
    )
    cargo build --release --locked -p yacs-gui --target-dir target || goto failed
)

if "%~1"=="" (
    "%gui%" "examples\counter\simulation.json"
) else (
    "%gui%" %*
)
set "status=%errorlevel%"
popd
exit /b %status%

:failed
popd
if "%~1"=="" pause
exit /b 1
