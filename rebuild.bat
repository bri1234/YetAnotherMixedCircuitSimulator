@echo off
setlocal
pushd "%~dp0" || exit /b 1

cargo clean --release --target-dir target || goto failed
cargo build --release --workspace --locked --target-dir target || goto failed
echo Rebuild complete. See target\release.
popd
exit /b 0

:failed
popd
echo Rebuild failed. 1>&2
pause
exit /b 1
