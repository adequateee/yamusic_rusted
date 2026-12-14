# Яндекс Музыка Rusted · Kitsune Edition

Неофициальный нативный клиент Яндекс Музыки и VK Музыки на Rust ([Slint 1.19](https://slint.dev) + [Skia](https://skia.org)) для Windows, Linux и Android: один процесс без Chromium и Electron.

[![Релиз](https://img.shields.io/github/v/release/adequateee/yamusic_rusted?label=%D1%80%D0%B5%D0%BB%D0%B8%D0%B7&color=ffd60a&labelColor=1c1c1f)](https://github.com/adequateee/yamusic_rusted/releases/latest)
![Платформы](https://img.shields.io/badge/Windows%20%7C%20Linux%20%7C%20Android-2b2b30?labelColor=1c1c1f)
[![GPL-3.0](https://img.shields.io/badge/%D0%BB%D0%B8%D1%86%D0%B5%D0%BD%D0%B7%D0%B8%D1%8F-GPL--3.0-2b2b30?labelColor=1c1c1f)](LICENSE)

<p align="center">
  <img src="docs/promo-v1.1.5.gif" width="720" alt="Промо Яндекс Музыка Rusted v1.1.5 Kitsune: переключение Яндекс и VK Музыки, разделение на 6 стемов HTDemucs 6s с живым микшером, локальный анализатор BPM, тональности и хромаграммы, нативное выделение текста и сборки для Windows, Linux и Android">
</p>

**Статус:** активный форк [yamusic-rs](https://github.com/SpolzerMod/yamusic-rs), актуальная версия в репозитории - `v1.1.8 (Kitsune Edition)`. Разделение треков на 6 стемов (`HTDemucs 6s`) находится в статусе тестирования. Распространяется по лицензии [GNU GPL-3.0-only](LICENSE).

> [!IMPORTANT]
> Это неофициальный клиент. Проект не связан с Яндексом и ВКонтакте и не поддерживается ими; все права на названия и товарные знаки принадлежат их владельцам.
> Для первичного входа нужен **аккаунт Яндекса** (для полных треков Яндекса требуется подписка Плюс). **VK Музыка** подключается дополнительно как второй источник музыки.

## Зачем этот клиент и чем он отличается

Вместо официального Electron-клиента (7 процессов и сотни мегабайт распакованных файлов) приложение работает в одном процессе и собирается в один файл `~30.3 МБ` для Windows (`yamusic_rusted.exe`), готовые пакеты для Linux (`AppImage`, `.deb`, `.rpm`) и `~9.2 МБ` APK для Android (`arm64-v8a`).

| Критерий | Официальный клиент (Electron) | Яндекс Музыка Rusted (Kitsune `v1.1.8`) |
| --- | --- | --- |
| Архитектура | Chromium + 7 процессов | Rust + Slint + Skia, 1 процесс |
| Размер сборки | Установщик + сотни МБ файлов | `~30.3 МБ` Windows `.exe`, пакеты Linux, `~9.2 МБ` Android APK |
| Источники музыки | Только Яндекс Музыка | Яндекс Музыка + VK Музыка, VK Микс и «Обзор» в одном окне |
| Разделение на стемы | Нет | Локальный HTDemucs 6s (6 каналов), живой микшер и экспорт в WAV (тест) |
| Анализ аудио | Нет | Локальный расчёт BPM, тональности и 12-полосной хромаграммы |
| Выделение текста | Web-рендер | Нативное выделение текста и копирование обложек во всём окне |

**Чего проект намеренно не делает:**
- не использует встроенный браузер или WebView2 для входа (авторизация идёт по коду на `ya.ru/device` и QR-коду VK ID + OTP);
- не содержит коммерческой цифровой подписи для `.exe` (целостность проверяется по `SHA-256` на странице релиза и внутри автообновлятора);
- не отправляет стороннюю телеметрию.

## Установка и первый запуск

### Windows (10 / 11 x64)

1. Скачайте `yamusic_rusted.exe` со страницы [последнего релиза](https://github.com/adequateee/yamusic_rusted/releases/latest).
2. Поместите файл в любую папку и запустите (установщик не требуется).
3. Войдите в Яндекс по коду на [ya.ru/device](https://ya.ru/device). При желании переключите тумблер внизу боковой панели на **VK** и отсканируйте QR-код приложением ВКонтакте.

> [!NOTE]
> Из-за отсутствия коммерческой подписи Windows SmartScreen может показать предупреждение при первом запуске («Подробнее» -> «Выполнить в любом случае»). Сверяйте `SHA-256` со страницей релиза.

```powershell
# Запуск сразу свёрнутым в системный трей
.\yamusic_rusted.exe --tray
```

- Данные и кэш: `%APPDATA%\yamusic_rusted` (`config.json`, `vk-covers.json`, `log.txt`, кэш стемов).

### Linux (`x86_64` и `aarch64`)

На странице [последнего релиза](https://github.com/adequateee/yamusic_rusted/releases/latest) публикуются готовые сборки из CI (Ubuntu 22.04, `glibc 2.35+`):
- универсальный `yamusic_rusted-x86_64.AppImage` / `yamusic_rusted-aarch64.AppImage`;
- пакеты `.deb` (Debian / Ubuntu) и `.rpm` (Fedora / openSUSE);
- для Arch Linux в репозитории подготовлен [packaging/aur/PKGBUILD](packaging/aur/PKGBUILD).

Настройки и логи хранятся в `~/.config/yamusic_rusted`, кэш - в `~/.cache/yamusic_rusted`.

### Android (`arm64-v8a`, Android 8+)

1. Скачайте `yamusic_rusted-arm64-v8a.apk` со страницы [последнего релиза](https://github.com/adequateee/yamusic_rusted/releases/latest).
2. Разрешите установку из неизвестных источников и установите пакет (`io.github.adequateee.yamusicrusted`).

## Возможности Kitsune Edition

### Яндекс Музыка и VK Музыка в одном окне

- **Переключатель Яндекс / VK** внизу боковой панели меняет логотип, навигацию и контекстную библиотеку.
- **VK Музыка:** «VK Микс» (бесконечный поток рекомендаций с защитой от повторов), экран «Обзор» на стартовой странице поиска, история поиска VK, «Мне нравится», свои и добавленные плейлисты, закрепление VK-плейлистов в боковую панель, синхронизированные и обычные тексты (с фолбеком в Яндекс), переход на страницу артиста в Яндекс Музыке.
- **QR-вход в VK ID:** авторизация по QR-коду приложения ВКонтакте и 6-значному OTP без браузера.
- **Автодобор обложек для VK:** цепочка **Яндекс Музыка -> Deezer -> iTunes** с очисткой тегов вроде `(Slowed + Reverb)`, `(Remix)`, `(feat. ...)` и `[vk.com/...]`. На диск сохраняются только шаблоны URL (`vk-covers.json`, до 5 000 записей); включается и отключается в настройках.
- **Скачивание треков на диск:**
  - Яндекс Музыка: MP3 и lossless FLAC с обложкой и тегами ID3/FLAC в `Музыка\Яндекс Музыка` (Windows) или `~/Музыка/Яндекс Музыка` (Linux), альбомы раскладываются в `Исполнитель/Альбом`.
  - VK Музыка: сохранение треков в MP3 (с тегами ID3 и обложкой) или HLS/AAC через `save_vk_track`.

### Разделение на 6 стемов (HTDemucs 6s, тест)

- **Живой 6-канальный микшер:** разделяет трек (длительностью до 15 минут) на 6 стерео-дорожек (`Вокал`, `Ударные`, `Бас`, `Гитара`, `Пианино`, `Остальное`) с регулировкой громкости каждого канала, кнопками `Solo`/`Mute`, быстрыми пресетами (`All`, `Karaoke`, `Acapella`, `No Drums`) и экспортом отдельных стемов в `.wav`.
- **Загрузка по требованию:** модель `htdemucs_6s_fp16.onnx` (`59 МБ`, `Ryan5453/demucs-next`) и библиотеки ONNX Runtime (DirectML GPU на Windows `x86_64`, CPU на Linux `x86_64` / `aarch64`) скачиваются только при первом включении функции и проверяются по `SHA-256`.

### Локальный анализатор аудио

- Фоновый поток декодирует до 75 с трека в моно 22.05 кГц и считает темп (**BPM**, 4-уровневый DWT Daubechies D4 + автокорреляция), музыкальную **тональность** (Krumhansl-Schmuckler) и 12-полосную **хромаграмму** (`C..B`).
- Карточка **«Анализ аудио»** открывается по клику на бейдж формата (`FLAC`, `MP3`, `AAC`) в нижней панели плеера.

### Аудиодвижок, интерфейс и интеграции

- **Яндекс Музыка:** «Моя волна» с колесом вайбов и выбором исполнителя, «Моя волна на двоих», «Для вас и Тренды», «Концерты», «Книги и подкасты» (перемотка `-15 с` / `+30 с`, синхронизация прогресса), «Тайник», поиск, история прослушиваний и загрузка локальных треков в плейлисты.
- **Звуковой тракт:** lossless FLAC в MP4, MP3 и AAC/HLS через `symphonia`, оконный sinc-ресемплинг (`rubato 5.1`), кроссфейд `1-10 с`, 10-полосный эквалайзер с пресетами, поддержка SOCKS-прокси (`socks` в `yamusic-core`).
- **Выделение текста и копирование обложек:** выделение мышью на любых экранах, `Ctrl+C` (включая русскую раскладку), ПКМ -> «Копировать» и «Скопировать изображение». Патчи `i-slint-core` и `i-slint-compiler` вынесены в [yamusic-slint-patch](https://github.com/adequateee/yamusic-slint-patch) и подключены через `[patch.crates-io]`.
- **Система и оформление:** светлая и тёмная темы, Acrylic-фон на Windows 11, режим «Лёгкий» без анимаций, горячие клавиши, регулировка громкости колесом мыши, мини-плеер, полноэкранный плеер с очередью и синхронным текстом, Discord Rich Presence, SMTC и трей (Windows), MPRIS D-Bus (Linux), локализация (`ru`, `en`, `uz`, `kk`), автообновление из релизов `adequateee/yamusic_rusted` с проверкой `SHA-256`.

### Мод «Kitsune Radio» для GTA VI

Отдельный мод [GTA-VI-Yandex-Radio](https://github.com/adequateee/GTA-VI-Yandex-Radio) добавляет станцию **«Kitsune Radio»** прямо на колесо радио в GTA VI (сборка `1.0.2.1` под `larp` / `VISE` / `ViceASI`) и из коробки подключается к `yamusic_rusted.exe` через Windows SMTC: звук идёт через игровой аудиодвижок машины с нормализацией громкости к `-14 LUFS`, на колесо выводятся название, исполнители и обложка трека, а настройки (включая транслитерацию кириллицы) задаются через `vi_radio.toml`.

## Сборка из исходников

Требуется **Rust 1.92+** (`rustup update stable`).

### Windows

Нужны **Visual Studio Build Tools** (C++ Desktop workload + Windows SDK для `rc.exe`):

```powershell
git clone https://github.com/adequateee/yamusic_rusted
cd yamusic_rusted
cargo test --workspace
cargo build --release
```

Готовый бинарник: `target\release\yamusic_rusted.exe`.

### Linux

```bash
sudo apt install build-essential pkg-config libasound2-dev libfontconfig1-dev libfreetype-dev \
  libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libx11-dev libx11-xcb-dev \
  libxcursor-dev libxi-dev libxrandr-dev
git clone https://github.com/adequateee/yamusic_rusted
cd yamusic_rusted
cargo test --workspace
cargo build --release
```

Готовый бинарник: `target/release/yamusic_rusted`. Для упаковки в `.deb`, `.rpm` и `AppImage` доступны `cargo deb --no-build`, `cargo generate-rpm` и `tools/appimage.sh`.

### Android

Нужны Android SDK (`ANDROID_HOME` с NDK, `build-tools` и `platforms`), JDK 11+ (`JAVA_HOME`) и цель `aarch64-linux-android` (сборка идёт напрямую без Gradle и `cargo-ndk`):

```powershell
# Windows (PowerShell)
powershell -NoProfile -ExecutionPolicy Bypass -File .\android\build.ps1 -Abi arm64-v8a
```

```bash
# Linux / CI
./tools/apk.sh
```

## Архитектура, безопасность и приватность

Проект разделён на общее ядро `crates/core` (`yamusic-core`), десктопную оболочку (`src/`, `ui/`) и Android-клиент (`android/`). Подробная карта модулей приведена в [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), правила сообщения об уязвимостях - в [SECURITY.md](SECURITY.md).

- **Шифрование токенов:** токены Яндекса и VK хранятся через **Windows DPAPI** или системную связку ключей Linux (Secret Service).
- **Сетевые обращения:** API Яндекса (`api.music.yandex.net`, `oauth.yandex.ru`, `ya.ru`), API и медиа-серверы VK (`api.vk.ru`, `oauth.vk.ru`, `*.vkuseraudio.net`, `*.userapi.com`), опциональный поиск обложек (`api.deezer.com`, `itunes.apple.com`), опциональная проверка обновлений (`api.github.com`), опциональная загрузка модели стемов и ONNX Runtime (`huggingface.co`, `api.nuget.org`) и локальный IPC Discord.

## Лицензия и благодарности

Основано на [SpolzerMod/yamusic-rs](https://github.com/SpolzerMod/yamusic-rs) (Copyright (c) 2026 Spolzer).
Код распространяется по лицензии [GNU GPL-3.0-only](LICENSE).

---

## English summary

**Yandex Music Rusted · Kitsune Edition** (`v1.1.8`) is an unofficial native **Yandex Music + VK Music** client written in Rust (Slint 1.19 + Skia) for Windows, Linux, and Android. It replaces the multi-process Electron desktop app with a single-process `~30.3 MB` Windows executable (`yamusic_rusted.exe`), Linux packages (`AppImage`, `.deb`, `.rpm`, AUR), and a `~9.2 MB` Android APK (`arm64-v8a`).

- **Two sources in one window:** Yandex / VK switcher, QR-code VK ID login (+ 6-digit OTP) with no embedded browser, endless **VK Mix**, VK Overview & search history, VK/Yandex lyrics, missing VK cover lookup (`Yandex -> Deezer -> iTunes`), and local track downloads for both Yandex Music (MP3/FLAC with tags) and VK Music (MP3 ID3 / HLS AAC).
- **6-stem separation (HTDemucs 6s, experimental):** live 6-channel mixer (`Vocals`, `Drums`, `Bass`, `Guitar`, `Piano`, `Other`) with `Solo`/`Mute`, quick presets (`All`, `Karaoke`, `Acapella`, `No Drums`), WAV export, and on-demand SHA-256-verified downloads of the `59 MB` FP16 ONNX model + ONNX Runtime (DirectML GPU on Windows x64, CPU on Linux).
- **Local DSP audio analyzer & text selection:** background BPM (4-level Daubechies D4 DWT + autocorrelation), musical key (Krumhansl-Schmuckler), 12-bin chromagram, plus full-window native text selection and image copy via `adequateee/yamusic-slint-patch`.
- **GTA VI Kitsune Radio mod:** companion mod [GTA-VI-Yandex-Radio](https://github.com/adequateee/GTA-VI-Yandex-Radio) integrates `yamusic_rusted.exe` into GTA VI's radio wheel via Windows SMTC (`larp` / `VISE` / `ViceASI`) with in-game car audio, `-14 LUFS` loudness normalization, track metadata, and cover art.
- **Requirements & license:** a Yandex account is required for initial login (Yandex Plus for full Yandex tracks). Licensed under [GNU GPL-3.0-only](LICENSE). Not affiliated with Yandex or VK.
