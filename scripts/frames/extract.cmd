@echo off
setlocal DisableDelayedExpansion
chcp 65001 >nul
if "%~1"=="" (
  echo 将一个短视频拖到这个文件上即可提取透明帧。
  pause
  exit /b 1
)
node "%~dp0extract.mjs" "%~f1"
if errorlevel 1 (
  pause
  exit /b 1
)
echo 已在视频旁保存动画和预览。
pause
