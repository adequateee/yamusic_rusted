# Яндекс Музыка Rusted · Kitsune Edition

Неофициальный нативный клиент Яндекс Музыки и VK Музыки на Rust ([Slint](https://slint.dev) + [Skia](https://skia.org)) для Windows, Linux и Android: один процесс без Chromium и Electron.

[![Релиз](https://img.shields.io/github/v/release/adequateee/yamusic_rusted?label=%D1%80%D0%B5%D0%BB%D0%B8%D0%B7&color=ffd60a&labelColor=1c1c1f)](https://github.com/adequateee/yamusic_rusted/releases/latest)
![Платформы](https://img.shields.io/badge/Windows%20%7C%20Linux%20%7C%20Android-2b2b30?labelColor=1c1c1f)
[![GPL-3.0](https://img.shields.io/badge/%D0%BB%D0%B8%D1%86%D0%B5%D0%BD%D0%B7%D0%B8%D1%8F-GPL--3.0-2b2b30?labelColor=1c1c1f)](LICENSE)

Активный форк [yamusic-rs](https://github.com/SpolzerMod/yamusic-rs) по лицензии [GNU GPL-3.0-only](LICENSE). Разделение треков на стемы находится в статусе тестирования.

> [!IMPORTANT]
> Неофициальный проект, не связанный с Яндексом и ВКонтакте. Для первичного входа нужен аккаунт Яндекса (для полных треков Яндекса требуется подписка Плюс). VK Музыка подключается дополнительно как второй источник.

## Установка

### Windows (10 / 11 x64)

1. Скачайте `yamusic_rusted.exe` со страницы [последнего релиза](https://github.com/adequateee/yamusic_rusted/releases/latest) и запустите (установщик не нужен).
2. Войдите в Яндекс по коду на [ya.ru/device](https://ya.ru/device). При желании переключите источник на **VK** внизу боковой панели и отсканируйте QR-код приложением ВКонтакте.

```powershell
# Запуск сразу свёрнутым в трей
.\yamusic_rusted.exe --tray
```

> [!NOTE]
> Из-за отсутствия коммерческой подписи Windows SmartScreen может показать предупреждение при первом запуске («Подробнее» -> «Выполнить в любом случае»). Целостность проверяется по `SHA-256` на странице релиза.

Данные и кэш хранятся в `%APPDATA%\yamusic_rusted`.

### Linux (`x86_64` и `aarch64`)

Готовые сборки на странице [последнего релиза](https://github.com/adequateee/yamusic_rusted/releases/latest) (Ubuntu 22.04+, `glibc 2.35+`): `AppImage`, `.deb` и `.rpm`. Настройки хранятся в `~/.config/yamusic_rusted`, кэш - в `~/.cache/yamusic_rusted`.

### Android (`arm64-v8a`, Android 8+)

Скачайте `yamusic_rusted-arm64-v8a.apk` со страницы [последнего релиза](https://github.com/adequateee/yamusic_rusted/releases/latest) и установите пакет `io.github.adequateee.yamusicrusted`.

## Возможности

### Яндекс Музыка и VK Музыка в одном окне

Переключатель внизу боковой панели меняет источник, навигацию и библиотеку без перезапуска, а стратегия переключения волны (`После трека`, `Сразу`, `Вручную`) и кнопка быстрого перехода настраиваются отдельно. Поддерживаются «Моя волна» с колесом вайбов, бесконечный «VK Микс», живая синхронизация **Ynison** для Яндекса (с полной изоляцией VK), «Обзор», поиск, закрепление плейлистов, QR-вход в VK ID (+ OTP) без браузера, выбор лучшего HLS-потока VK с определением реального кодека и битрейта, автодобор недостающих обложек и скачивание треков на диск с тегами.

<p align="center">
  <img src="docs/demo-sources.webp" width="840" alt="Переключение между Яндекс Музыкой (Моя волна) и VK Музыкой (VK Микс) в одном окне">
</p>

### Разделение на 6 стемов (HTDemucs 6s, тест)

Живой 6-канальный микшер раскладывает трек на дорожки (`Вокал`, `Ударные`, `Бас`, `Гитара`, `Пианино`, `Остальное`) с кнопками `Solo`/`Mute`, быстрыми пресетами (`Все`, `Караоке`, `Акапелла`, `Минус ударные`) и экспортом в `.wav`. Модель и ONNX Runtime (DirectML GPU на Windows x64, CPU на Linux) скачиваются только при первом включении с проверкой `SHA-256`.

<p align="center">
  <img src="docs/demo-stems.webp" width="840" alt="Живой 6-канальный микшер стемов HTDemucs 6s с пресетами Караоке и Акапелла">
</p>

### Кинетические тексты песен и LRCLIB (ПК)

Полноэкранный режим текста работает в двух вариантах: классическая лента и нативная кинетическая типографика (в половинном виде с обложкой или на всё окно). В движке 38 процедурных композиций, 22 стиля переходов, 6 режимов камеры, вынос эдлибов в отдельный слой, встроенные OFL-шрифты с кириллицей, живая реакция на бас и VSync-рендер до 240+ Гц с полной остановкой на паузе. Если у Яндекса или VK нет синхронного текста, клиент автоматически подхватывает его из **LRCLIB**; прямо на экране доступны панель настроек, подстройка смещения таймингов и перезагрузка текста.

### Локальный анализатор аудио

Фоновый анализ прямо в клиенте определяет темп (**BPM**), музыкальную **тональность** и 12-полосную **хромаграмму** (`C..B`). Карточка открывается по клику на бейдж формата (`FLAC`, `MP3`, `AAC`) в панели плеера.

<p align="center">
  <img src="docs/demo-analysis.webp" width="840" alt="Карточка локального анализа аудио: формат, BPM, тональность и 12-полосная хромаграмма">
</p>

### Стеклянный фон и прозрачный мини-плеер

На Windows доступен полупрозрачный стеклянный фон (Acrylic) как для основного окна, так и для компактного мини-плеера поверх всех окон. В обычном режиме работают светлая, тёмная и системная темы, а также режим «Лёгкий» без анимаций.

<p align="center">
  <img src="docs/demo-glass.webp" width="840" alt="Стеклянный фон Windows Acrylic и переход в прозрачный мини-плеер поверх окон">
</p>

### Что ещё умеет клиент

- **Звук:** lossless FLAC, MP3 и AAC/HLS, оконный sinc-ресемплинг, мягкое ограничение пиков, кроссфейд, 10-полосный эквалайзер с пресетами, поддержка SOCKS-прокси.
- **Контент и интерфейс:** полноэкранный плеер с очередью, лентой и кинетикой текста, подкасты и книги, нативное выделение текста и копирование обложек во всём окне, дисковый кэш обложек, локализация (`ru`, `en`, `uz`, `kk`).
- **Интеграции:** живая синхронизация Ynison (ПК и Android), Discord Rich Presence, системная медиа-панель Windows (SMTC с обложками) и трей, системный трей и MPRIS D-Bus на Linux, встроенное автообновление с проверкой `SHA-256`.
- **Безопасность токенов:** токены шифруются через Windows DPAPI или системную связку ключей Linux (Secret Service).

## Мод «Kitsune Radio» для GTA VI

Отдельный мод [GTA-VI-Yandex-Radio](https://github.com/adequateee/GTA-VI-Yandex-Radio) добавляет станцию **«Kitsune Radio»** прямо на колесо радио в GTA VI (сборка `1.0.2.1` под `larp` / `VISE` / `ViceASI`) и из коробки работает с `yamusic_rusted.exe` через Windows SMTC: звук идёт через игровой аудиодвижок машины с нормализацией к `-14 LUFS`, на колесо выводятся название, исполнители и обложка трека.

## Чего проект намеренно не делает

- Не использует встроенный браузер или WebView2 для авторизации.
- Не содержит коммерческой цифровой подписи для `.exe` (проверка целостности идёт по `SHA-256`).
- Не отправляет стороннюю телеметрию.

<details>
<summary><b>Сборка из исходников и архитектура</b></summary>

Требуется **Rust 1.92+** (`rustup update stable`). Карта модулей и устройства крейтов - в [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), политика безопасности - в [SECURITY.md](SECURITY.md).

**Windows** (нужны Visual Studio Build Tools с C++ Desktop workload и Windows SDK):

```powershell
git clone https://github.com/adequateee/yamusic_rusted
cd yamusic_rusted
cargo test --workspace
cargo build --release
```

**Linux (Debian / Ubuntu):**

```bash
sudo apt install build-essential pkg-config libasound2-dev libfontconfig1-dev libfreetype-dev \
  libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libx11-dev libx11-xcb-dev \
  libxcursor-dev libxi-dev libxrandr-dev
git clone https://github.com/adequateee/yamusic_rusted
cd yamusic_rusted
cargo test --workspace
cargo build --release
```

Для упаковки в `.deb`, `.rpm` и `AppImage` доступны `cargo deb --no-build`, `cargo generate-rpm` и `tools/appimage.sh`.

**Android** (нужны `ANDROID_HOME` с NDK / build-tools / platforms, JDK 11+ и цель `aarch64-linux-android`):

```powershell
# Windows
powershell -NoProfile -ExecutionPolicy Bypass -File .\android\build.ps1 -Abi arm64-v8a
```

```bash
# Linux / CI
./tools/apk.sh
```

</details>

## Лицензия и благодарности

Основано на [SpolzerMod/yamusic-rs](https://github.com/SpolzerMod/yamusic-rs) (Copyright (c) 2026 Spolzer). Распространяется по лицензии [GNU GPL-3.0-only](LICENSE).

---

## English summary

**Yandex Music Rusted · Kitsune Edition** is an unofficial native **Yandex Music + VK Music** desktop and mobile client written in Rust (Slint + Skia) for Windows, Linux, and Android - single-process, without Chromium or Electron. It combines both streaming sources with QR VK ID login, Ynison live sync, native kinetic lyrics (38 layouts, 22 transitions, VSync up to 240+ Hz, LRCLIB fallback), experimental 6-stem separation (HTDemucs 6s), a local BPM/key/chromagram audio analyzer, Windows Acrylic glass and translucent mini-player, track downloads, and companion [GTA VI Kitsune Radio](https://github.com/adequateee/GTA-VI-Yandex-Radio) support via Windows SMTC. Requires a Yandex account for initial sign-in (Yandex Plus for full Yandex tracks). Licensed under [GNU GPL-3.0-only](LICENSE).
