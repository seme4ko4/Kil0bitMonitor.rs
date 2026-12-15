# Kil0bit System Monitor (Rust)

Лёгкий и быстрый системный монитор-оверлей для панели задач Windows 11, написанный на **Rust + Slint**.

## Возможности

- **Нативный Win32-оверлей** (`WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW`, рендер через `tiny-skia` + `ab_glyph` + `UpdateLayeredWindow`).
- **Привязка к панели задач** (`Shell_TrayWnd`), блокировка позиции, открытие настроек по ПКМ.
- **Живая телеметрия:** CPU (`GetSystemTimes`), RAM (`GlobalMemoryStatusEx`), NVIDIA GPU и температура (`nvml-wrapper`), сеть UP/DN (`GetIfTable2`), диск `C:` (`GetDiskFreeSpaceExW`).
- **Окно настроек на Slint** (тёмная тема Fluent Dark, векторные SVG-иконки, живой предпросмотр оверлея, software-рендерер без OpenGL/WebView).
- **Одиночный автономный `.exe`** (~10 МБ со статическим CRT `+crt-static`, без .NET и сторонних DLL).

## Сборка

```powershell
cargo build --release
```

Готовый файл: `target/release/kil0bit-system-monitor.exe`.

## Оригинал

Идея и оригинальный проект: **KB - kil0bit** — https://github.com/kil0bit-kb/kil0bit-system-monitor
