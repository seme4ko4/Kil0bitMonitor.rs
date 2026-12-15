# Kil0bit System Monitor (Rust)

Лёгкий и быстрый системный монитор-оверлей для панели задач Windows 11, полностью переписанный на **Rust + Slint**.

## ✨ Возможности

- **Нативный Win32-оверлей** (`WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW`, рендер через `tiny-skia` + `ab_glyph` + `UpdateLayeredWindow`).
- **Привязка к панели задач** (`Shell_TrayWnd`), блокировка позиции, открытие настроек по **ПКМ**.
- **Живая телеметрия:**
  - **CPU** — Win32 `GetSystemTimes`
  - **RAM** — Win32 `GlobalMemoryStatusEx`
  - **NVIDIA GPU и температура** — `nvml-wrapper`
  - **Сеть (UP / DN)** — Win32 IP Helper (`GetIfTable2`)
  - **Диск `C:`** — Win32 `GetDiskFreeSpaceExW`
- **Окно настроек на Slint** — тёмная тема Fluent Dark, векторные SVG-иконки, живой предпросмотр оверлея, software-рендерер без OpenGL и WebView.
- **Один автономный `.exe`** (~10 МБ со статически слинкованным CRT `+crt-static`, без .NET и сторонних DLL).

## 📂 Структура проекта

```text
Kil0bitSystemMonitor-Rust/
├── .cargo/
│   └── config.toml               # Статическая линковка CRT (+crt-static) для MSVC
├── assets/
│   ├── icon.ico                  # Иконка исполняемого файла (.exe)
│   └── icon.png                  # Иконка окна настроек
├── src/
│   ├── main.rs                   # Точка входа, Slint event loop, связывание UI и оверлея
│   ├── config.rs                 # AppConfig, загрузка/сохранение JSON (portable и %APPDATA%)
│   ├── overlay.rs                # Нативный Win32-оверлей, привязка к Shell_TrayWnd, рендер
│   └── telemetry.rs              # Сбор телеметрии (CPU, RAM, NVIDIA GPU, сеть, диск)
├── ui/
│   ├── app.slint                 # Главное окно настроек (сайдбар, контент, нижняя панель)
│   ├── theme.slint               # Палитра и метрики Fluent Dark
│   ├── components.slint          # Переиспользуемые виджеты и живой OverlayPreview
│   ├── icons/                    # Векторные SVG-иконки интерфейса
│   │   ├── home.svg
│   │   ├── settings.svg
│   │   ├── monitoring.svg
│   │   ├── appearance.svg
│   │   ├── about.svg
│   │   ├── refresh.svg
│   │   └── check.svg
│   └── pages/                    # Экраны настроек
│       ├── home.slint            # Главная
│       ├── general.slint         # Общие настройки
│       ├── monitoring.slint      # Выбор датчиков и оборудования
│       ├── appearance.slint      # Внешний вид + живой предпросмотр оверлея
│       └── about.slint           # О программе
├── build.rs                      # Компиляция ui/app.slint и вшивание assets/icon.ico в .exe
├── Cargo.toml                    # Зависимости и профиль релизной сборки (opt-level="z", LTO)
└── README.md
```

## 🛠 Сборка

Требуется установленный **Rust** (`stable-x86_64-pc-windows-msvc`):

```powershell
cargo build --release
```

Готовый одиночный файл: `target/release/kil0bit-system-monitor.exe`.

## ⚙️ Конфигурация

- По умолчанию настройки сохраняются в `%APPDATA%\kil0bit-system-monitor-rust\config.json`.
- **Portable-режим:** если создать пустой `config.json` рядом с `.exe`, настройки будут храниться в папке с программой.

## 🙏 Оригинал

Идея и оригинальный проект: **KB - kil0bit** — https://github.com/kil0bit-kb/kil0bit-system-monitor
