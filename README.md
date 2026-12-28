# Яндекс Музыка Rusted · Kitsune Edition

Неофициальный нативный клиент Яндекс Музыки и VK Музыки на Rust без Chromium и Electron: [Slint](https://slint.dev) + [Skia](https://skia.org) на Windows и Linux, Jetpack Compose + Media3 поверх общего ядра (UniFFI) на Android.

[![Релиз](https://img.shields.io/github/v/release/adequateee/yamusic_rusted?label=%D1%80%D0%B5%D0%BB%D0%B8%D0%B7&color=ffd60a&labelColor=1c1c1f)](https://github.com/adequateee/yamusic_rusted/releases/latest)
![Платформы](https://img.shields.io/badge/Windows%20%7C%20Linux%20%7C%20Android-2b2b30?labelColor=1c1c1f)
[![GPL-3.0](https://img.shields.io/badge/%D0%BB%D0%B8%D1%86%D0%B5%D0%BD%D0%B7%D0%B8%D1%8F-GPL--3.0-2b2b30?labelColor=1c1c1f)](LICENSE)

Активный форк [yamusic-rs](https://github.com/SpolzerMod/yamusic-rs) по лицензии [GNU GPL-3.0-only](LICENSE).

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

### Android (`arm64-v8a`, Android 10+)

Скачайте `yamusic_rusted-arm64-v8a.apk` со страницы [последнего релиза](https://github.com/adequateee/yamusic_rusted/releases/latest) и установите пакет `io.github.adequateee.yamusicrusted` (требуется Android 10 / API 29 или выше).

## Возможности

### Яндекс Музыка, VK Музыка и микс волн

Переключатель внизу боковой панели меняет источник, навигацию и библиотеку без перезапуска, а стратегия переключения волны (`После трека`, `Сразу`, `Вручную`) и кнопка быстрого перехода настраиваются отдельно. Поддерживаются «Моя волна» с колесом вайбов, бесконечный «VK Микс», режим **«Смешать Я + VK»** (параллельная подгрузка из «Моей волны» и «VK Микса», настраиваемая доля 10-90%, режимы чередования, кросс-дедупликация с приоритетом Яндекса и строгая изоляция от Ynison), живая синхронизация **Ynison** для Яндекса, «Обзор», поиск, закрепление плейлистов, QR-вход в VK ID (+ OTP) без браузера, выбор лучшего HLS-потока VK с определением реального кодека и битрейта, автодобор недостающих обложек и скачивание треков на диск с тегами.

<p align="center">
  <img src="docs/demo-sources.webp" width="840" alt="Переключение между Яндекс Музыкой (Моя волна) и VK Музыкой (VK Микс) в одном окне">
</p>

### Подмена треков и внешние источники (ПК и Android)

Функция включена по умолчанию и управляется в разделе «Настройки проекта»: доступны общий переключатель, список внешних HTTPS-источников формата `list_v2.json` с ручным обновлением (по умолчанию подключены каталоги `FkCensorData` и `FckCensorData`, GitHub-ссылки `/blob/` и `/raw/` автоматически преобразуются в raw-URL) и локальные подмены отдельных треков по ссылке или файлу прямо из контекстного меню трека. Для подменённых треков разворачивается обёртка `substituted`, догружаются реальные названия, исполнители, обложки и порядок треков в альбоме, скрытые артисты и их релизы подмешиваются в поиск и на страницу исполнителя, а рядом с бейджем `!` / `E` отображается векторная иконка 🤙.

### Android-клиент на Jetpack Compose

Мобильный клиент написан на Kotlin + Jetpack Compose + Material 3 + Media3 + Coil 3 поверх общего ядра `yamusic-core` (UniFFI). Включены анимированный AGSL-фон Волны с бесконечным круговым Колесом волн и свайпами треков, компактный мини-плеер со встроенной заливкой прогресса, полноэкранный плеер с фоновыми микро-клипами (ExoPlayer) и прокруткой под плеер (волна по треку, карточка артиста, похожие треки, добавление в плейлисты), живой теневой пульт **Ynison** для управления воспроизведением и громкостью ПК без перехвата звука, сервис `MediaLibraryService` с централизованным `AudioFocus`, поддержка **Android Auto**, 10-полосный эквалайзер, таймер сна, два виджета **Glance** на рабочий стол (плеер и быстрый запуск Волны), офлайн-библиотека с экспортом в папку `Music` (`MediaStore`), а также вход в Яндекс через Custom Tabs и в VK по QR-коду, ссылке или 2FA.

### Разделение на 6 стемов (HTDemucs 6s)

Живой 6-канальный микшер раскладывает трек на дорожки (`Вокал`, `Ударные`, `Бас`, `Гитара`, `Пианино`, `Остальное`) с кнопками `Solo`/`Mute`, быстрыми пресетами (`Все`, `Караоке`, `Акапелла`, `Минус ударные`) и экспортом в `.wav`. Модель и ONNX Runtime (DirectML GPU на Windows x64, CPU на Linux) скачиваются только при первом включении с проверкой `SHA-256`.

<p align="center">
  <img src="docs/demo-stems.webp" width="840" alt="Живой 6-канальный микшер стемов HTDemucs 6s с пресетами Караоке и Акапелла">
</p>

### Кинетические тексты песен и LRCLIB (ПК и Android)

Общий движок кинетической типографики работает и на ПК, и на Android. Полноэкранный режим текста поддерживает классическую ленту и кинетику в портретной, разделённой и альбомной компоновке. В движке 38 процедурных композиций, 22 стиля переходов, 6 режимов камеры, вынос эдлибов в отдельный слой, встроенные OFL-шрифты с кириллицей, живая реакция на бас и VSync-рендер до 240+ Гц с полной остановкой на паузе на ПК. Если у Яндекса или VK нет синхронного текста, клиент автоматически подхватывает его из **LRCLIB**; прямо на экране доступны панель настроек, подстройка смещения таймингов и перезагрузка текста.

### Распознавание музыки (Shazam v5)

Акустический отпечаток рассчитывается локально на чистом Rust без сторонних API-ключей. На ПК клиент слушает системный звук (WASAPI Loopback на Windows, `parec` на Linux) или микрофон с автоматической паузой плеера, на Android - микрофон. Распознанный трек открывается карточкой с обложкой и кнопками быстрого поиска в обоих каталогах (Яндекс и VK).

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

- **Звук:** lossless FLAC, MP3 и AAC/HLS, оконный sinc-ресемплинг, мягкое ограничение пиков, настраиваемый кроссфейд (1-10 с), 10-полосный эквалайзер с пресетами, поддержка SOCKS-прокси.
- **Контент и интерфейс:** полноэкранный плеер с очередью, лентой и кинетикой текста, подкасты и книги, нативное выделение текста и копирование обложек во всём окне на ПК, дисковый кэш обложек, локализация (`ru`, `en`, `uz`, `kk`).
- **Интеграции:** живая синхронизация и теневой пульт Ynison (ПК и Android), Discord Rich Presence, системная медиа-панель Windows (SMTC с обложками) и трей, настраиваемый глобальный перехват колеса и клавиш громкости на Windows (из трея и поверх игр, шаг 1-10%), системный трей и MPRIS D-Bus на Linux, Android Auto и виджеты Glance, встроенное автообновление с проверкой `SHA-256`.
- **Безопасность токенов:** токены шифруются через Windows DPAPI, системную связку ключей Linux (Secret Service) или Android Keystore.

## Мод «Kitsune Radio» для GTA VI

Отдельный мод [GTA-VI-Yandex-Radio](https://github.com/adequateee/GTA-VI-Yandex-Radio) добавляет станцию **«Kitsune Radio»** прямо на колесо радио в GTA VI (сборка `1.0.2.1` под `larp` / `VISE` / `ViceASI`) и из коробки работает с `yamusic_rusted.exe` через Windows SMTC: звук идёт через игровой аудиодвижок машины с нормализацией к `-14 LUFS`, на колесо выводятся название, исполнители и обложка трека.

## Чего проект намеренно не делает

- Не использует встроенный WebView / WebView2 для авторизации (на Android вход в Яндекс выполняется через системный Custom Tabs).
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

**Android** (нужны `ANDROID_HOME` с NDK / build-tools / platforms, JDK 17+ и цель `aarch64-linux-android`; на Linux для сборки host `uniffi-bindgen` также нужны `libasound2-dev` и `pkg-config`):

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

**Yandex Music Rusted · Kitsune Edition** is an unofficial native **Yandex Music + VK Music** client written in Rust without Chromium or Electron: Slint + Skia on Windows and Linux, and Jetpack Compose + Media3 + Rust/UniFFI on Android (Android 10+). It combines both streaming sources with a mixed Yandex+VK wave, track overrides and external `list_v2.json` sources (on by default with `substituted` metadata hydration, hidden artist search, and a 🤙 badge), QR/2FA VK ID login, Ynison live sync and shadow remote control, micro-clips on Android, Android Auto and Glance widgets, offline library with MediaStore export, shared kinetic lyrics (38 layouts, 22 transitions, LRCLIB fallback, PC & Android), 6-stem separation (HTDemucs 6s), built-in Shazam v5 music recognition (system loopback or mic), a local BPM/key/chromagram audio analyzer, Windows Acrylic glass, translucent mini-player, configurable Windows volume wheel/key hook, token encryption (DPAPI / Secret Service / Android Keystore), and companion [GTA VI Kitsune Radio](https://github.com/adequateee/GTA-VI-Yandex-Radio) support via Windows SMTC. Requires a Yandex account for initial sign-in (Yandex Plus for full Yandex tracks). Licensed under [GNU GPL-3.0-only](LICENSE).
