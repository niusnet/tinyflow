# TinyFlow — Script de preparación rápida para Windows 11
# Ejecutar en PowerShell: .\scripts\windows-setup.ps1

$ErrorActionPreference = "Stop"

Write-Host "=== TinyFlow (TinyASR) — Verificando entorno de Windows 11 ===" -ForegroundColor Cyan

function Require-Command($name, $installUrl) {
    if (-not (Get-Command $name -ErrorAction SilentlyContinue)) {
        Write-Host "[FALTA] No se encontró '$name'. Instálalo desde: $installUrl" -ForegroundColor Red
        exit 1
    } else {
        Write-Host "[OK] $name disponible." -ForegroundColor Green
    }
}

Require-Command "node" "https://nodejs.org/"
Require-Command "npm" "https://nodejs.org/"
Require-Command "cargo" "https://rustup.rs/"
Require-Command "rustc" "https://rustup.rs/"

Write-Host "`nInstalando dependencias del frontend..." -ForegroundColor Cyan
npm install

Write-Host "`nVerificando compilación de TypeScript y Vite..." -ForegroundColor Cyan
npm run build

Write-Host "`n¡Listo! Ahora puedes ejecutar:" -ForegroundColor Green
Write-Host "  Modo desarrollo : npm run tauri dev"
Write-Host "  Instalador .exe : npm run tauri build"
Write-Host "  Atajo por defecto en Windows 11: Ctrl+Shift+Space"
