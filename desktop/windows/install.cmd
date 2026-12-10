@echo off
rem Flux Music kurulumu (kaldirmak icin: install.cmd -Remove)
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1" %*
if errorlevel 1 pause
