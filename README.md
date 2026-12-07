<div align="center">

<img src="icons/logo.png" width="88" height="88" alt="Иконка Яндекс Музыка Rusted Kitsune Edition">&nbsp;&nbsp;&nbsp;<img src="icons/vk-logo.png" width="88" height="88" alt="Иконка VK Музыка">

# Яндекс Музыка Rusted · Kitsune Edition

**Неофициальный клиент Яндекс Музыки и VK Музыки на Rust (Slint + CPU Skia) для Windows, Linux и Android: один бинарник без Chromium и Electron.**

[![Релиз](https://img.shields.io/github/v/release/adequateee/yamusic_rusted?label=%D1%80%D0%B5%D0%BB%D0%B8%D0%B7&color=ffd60a&labelColor=1c1c1f)](https://github.com/adequateee/yamusic_rusted/releases/latest)
[![Сборка CI](https://img.shields.io/github/actions/workflow/status/adequateee/yamusic_rusted/build.yml?branch=main&label=CI&labelColor=1c1c1f)](https://github.com/adequateee/yamusic_rusted/actions)
![Платформы](https://img.shields.io/badge/Windows%20%7C%20Linux%20%7C%20Android-2b2b30?labelColor=1c1c1f)
[![GPL-3.0](https://img.shields.io/badge/%D0%BB%D0%B8%D1%86%D0%B5%D0%BD%D0%B7%D0%B8%D1%8F-GPL--3.0-2b2b30?labelColor=1c1c1f)](LICENSE)

<br>

<img src="docs/promo.gif" width="720" alt="Промо Яндекс Музыка Rusted v1.1.0 Kitsune: переключатель Яндекс и VK Микс, выделение текста, локальный анализатор BPM, тональности и хромаграммы, сборки для Windows и Android">

</div>

**Яндекс Музыка Rusted** (`v1.1.1 (Kitsune)`) - активный форк [yamusic-rs](https://github.com/SpolzerMod/yamusic-rs) на Rust с интерфейсом на [Slint 1.19.1](https://slint.dev) и программным рендером [Skia](https://skia.org) на CPU. Вместо официального Electron-клиента (7 процессов и сотни мегабайт ОЗУ) приложение собирается в один файл `~28.7 МБ` для Windows (`yamusic_rusted.exe`) и `~9.2 МБ` APK для Android (`arm64-v8a`), работая в одном процессе.

> [!IMPORTANT]
> Это неофициальный клиент. Проект не связан с Яндексом и ВКонтакте и не поддерживается ими; все права на названия и товарные знаки принадлежат их владельцам.
> Для первичного входа нужен **аккаунт Яндекса** (для полных треков Яндекса требуется подписка Плюс). **VK Музыка** подключается дополнительно как второй источник музыки.

## Зачем этот форк и чем он отличается

| Критерий | Официальный клиент (Electron) | Яндекс Музыка Rusted (Kitsune) |
| --- | --- | --- |
| Архитектура | Chromium + 7 процессов | Rust + Slint + CPU Skia, 1 процесс |
| Размер сборки | Установщик + сотни МБ распакованных файлов | `~28.7 МБ` Windows `.exe`, `~9.2 МБ` Android APK |
| Источники музыки | Только Яндекс Музыка | Яндекс Музыка + VK Музыка и VK Микс в одном окне |
| Анализ аудио | Нет | Локальный расчёт BPM, тональности и хромаграммы |
| Выделение текста | Web-рендер | Нативное выделение и копирование текста и обложек во всём окне |

**Чего проект намеренно не делает:**
- не скачивает треки из VK Музыки на диск (сохранение с тегами работает только для Яндекс Музыки);
- не использует встроенный браузер или WebView2 для входа (авторизация идёт по коду Яндекса и QR-коду VK ID);
- не содержит коммерческой цифровой подписи для `.exe` (целостность проверяется по `SHA-256` на странице релиза и внутри автообновлятора).

## Что добавлено в форке

- **Два источника в одном окне (Яндекс Музыка и VK Музыка):** переключатель **Яндекс / VK** внизу боковой панели. В режиме VK меняются логотип и меню (**VK Микс**, поиск, «Мне нравится», свои и добавленные плейлисты, закрепление VK-плейлистов в боковую панель).
- **QR-вход в VK ID:** авторизация по QR-коду приложения ВКонтакте и 6-значному коду подтверждения (OTP), без браузера.
- **VK Микс и тексты:** бесконечный поток рекомендаций с защитой от повторов, синхронизированные и обычные тексты VK (с фолбеком в Яндекс), переход на страницу исполнителя в Яндекс Музыке по клику на артиста.
- **Автодобор обложек для VK:** цепочка **Яндекс Музыка -> Deezer -> iTunes** с очисткой лишних тегов вроде `(Slowed + Reverb)`, `(Remix)`, `(feat. ...)` и `[vk.com/...]`. На диск сохраняются только шаблоны URL (`vk-covers.json`, до 5 000 записей), а картинки живут в LRU-кэше `16 МБ` RAM (`8 МБ` в режиме «Лёгкий»). Включается и отключается в настройках.
- **Локальный анализатор BPM, тональности и хромаграммы:** фоновый поток декодирует до 75 с трека в моно 22.05 кГц (кэш в памяти до 128 треков), считает темп (4-уровневый DWT Daubechies D4 + автокорреляция), тональность (Krumhansl-Schmuckler) и 12-полосную хромаграмму (`C..B`). Карточка **«Анализ аудио»** открывается по клику на бейдж формата (`FLAC`, `MP3 320`, `AAC`) в нижней панели.
- **Выделение текста и копирование обложек:** браузерное выделение мышью на любых экранах, `Ctrl+C` (включая русскую раскладку), ПКМ -> **«Копировать»** и ПКМ по картинкам -> **«Скопировать изображение»**. Патчи `i-slint-core` и `i-slint-compiler` вынесены в отдельный репозиторий [yamusic-slint-patch](https://github.com/adequateee/yamusic-slint-patch) и подключены через `[patch.crates-io]`.
- **Android-версия (`arm64-v8a`):** мобильный клиент на общем ядре `yamusic-core` с QR-входом VK, системными панелями Android 15+, адаптивной иконкой Kitsune и скачиванием альбомов Яндекса.
- **Прочие удобства:** регулировка громкости колесом мыши (на панели плеера, в мини-плеере и на волне), автосброс кэша иконки Windows (`SHChangeNotify`) при автообновлении, брендинг и иконка **Kitsune Edition** (`v1.1.1`), собственный Discord Rich Presence («Яндекс Музыка Rusted» со ссылками и иконками для Яндекса и VK).

## Основные возможности

- **Яндекс Музыка:** «Моя волна» с колесом вайбов и выбором исполнителя, «Моя волна на двоих», «Для вас и Тренды», «Концерты», «Книги и подкасты» (полный чарт подкастов, перемотка `-15 с` / `+30 с`, синхронизация прогресса), «Тайник», поиск, история прослушиваний с автообновлением и загрузка локальных треков в плейлисты.
- **Аудиодвижок:** lossless FLAC в MP4, MP3 и AAC/HLS через `symphonia`, оконный sinc-ресемплинг (`rubato 5.1`), плавный кроссфейд `1-10 с`, 10-полосный эквалайзер с мягким лимитером и пресетами.
- **Сохранение треков Яндекса:** скачивание с обложкой и тегами ID3/FLAC в `Музыка\Яндекс Музыка` (Windows) или `~/Музыка/Яндекс Музыка` (Linux), альбомы раскладываются в `Исполнитель/Альбом`.
- **Оформление и интеграция:** светлая и тёмная темы, Acrylic-фон на Windows 11, режим «Лёгкий» без анимаций, настраиваемые горячие клавиши, мини-плеер поверх окон, полноэкранный плеер с очередью и синхронным текстом, Discord Rich Presence, автозапуск и трей (Windows), SMTC (Windows) и MPRIS D-Bus (Linux).
- **Локализация и автообновление:** языки `ru`, `en`, `uz`, `kk` (подхватываются из `app.asar` официального клиента при его наличии; без него интерфейс на русском); встроенное обновление из релизов `adequateee/yamusic_rusted` с проверкой размера и `SHA-256`.

## Установка

### Windows (10 / 11 x64)

1. Скачайте `yamusic_rusted.exe` со страницы [последнего релиза](https://github.com/adequateee/yamusic_rusted/releases/latest).
2. Положите файл в любую удобную папку и запустите (установщик не нужен).
3. Войдите в Яндекс по коду на [ya.ru/device](https://ya.ru/device). При желании переключите тумблер внизу боковой панели на **VK** и отсканируйте QR-код приложением ВКонтакте.

> [!NOTE]
> Из-за отсутствия коммерческой подписи Windows SmartScreen может предупредить при первом запуске («Подробнее» -> «Выполнить в любом случае»). Сверяйте `SHA-256` со страницей релиза.

- Запуск сразу в трей: `yamusic_rusted.exe --tray`
- Данные и кэш: `%APPDATA%\yamusic_rusted` (`config.json`, `vk-covers.json`, `log.txt`)

### Android (`arm64-v8a`)

1. Скачайте `yamusic_rusted-arm64-v8a.apk` (`~9.2 МБ`) со страницы [последнего релиза](https://github.com/adequateee/yamusic_rusted/releases/latest).
2. Разрешите установку из неизвестных источников и установите поверх предыдущей версии (пакет `io.github.adequateee.yamusicrusted`).

### Linux

Готовые бинарники пока публикуются только для Windows и Android; на Linux приложение собирается из исходников (см. ниже). Настройки и логи хранятся в `~/.config/yamusic_rusted`, кэш - в `~/.cache/yamusic_rusted`.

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
sudo apt install build-essential pkg-config libasound2-dev libfontconfig1-dev libfreetype-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libx11-dev libx11-xcb-dev libxcursor-dev libxi-dev libxrandr-dev
git clone https://github.com/adequateee/yamusic_rusted
cd yamusic_rusted
cargo build --release
```

Готовый бинарник: `target/release/yamusic_rusted`.

### Android

Нужны Android SDK/NDK, цель `aarch64-linux-android` и `cargo-ndk` (скрипт сборки сам упаковывает и подписывает APK):

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\android\build.ps1 -Abi arm64-v8a
```

## Архитектура и приватность

Проект разделён на общее ядро `crates/core` (`yamusic-core`), десктопную оболочку (`src/gui/`, `src/platform/`, `ui/`) и Android-приложение (`android/`). Подробная карта модулей и потоков данных описана в [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

- **Шифрование токенов:** токены Яндекса и VK хранятся в зашифрованном виде через **Windows DPAPI** или системную связку ключей Linux (Secret Service).
- **Сетевые обращения:** API Яндекса (`api.music.yandex.net`, `oauth.yandex.ru`, `ya.ru`), API и медиа-серверы VK (`api.vk.ru`, `oauth.vk.ru`, `*.vkuseraudio.net`, `*.userapi.com`), опциональный поиск обложек (`api.deezer.com`, `itunes.apple.com`), опциональная проверка обновлений (`api.github.com`) и локальный IPC Discord. Сторонней телеметрии нет.

## Лицензия и благодарности

Основано на [SpolzerMod/yamusic-rs](https://github.com/SpolzerMod/yamusic-rs) (Copyright (c) 2026 Spolzer).
Код распространяется по лицензии [GNU GPL-3.0-only](LICENSE).

---

## English summary

**Yandex Music Rusted · Kitsune Edition** (`v1.1.1`) is an unofficial native **Yandex Music + VK Music** client written in Rust (Slint 1.19.1 + CPU Skia) for Windows, Linux, and Android. It replaces the multi-process Electron desktop app with a single `~28.7 MB` Windows executable (`yamusic_rusted.exe`) and a `~9.2 MB` Android APK (`arm64-v8a`).

- **Two sources in one app:** Yandex / VK switcher, QR-code VK ID login (+ 6-digit OTP) with no embedded browser, endless **VK Mix**, sidebar VK playlist pins, VK/Yandex lyrics, and missing VK cover lookup (`Yandex -> Deezer -> iTunes`).
- **Local DSP audio analyzer:** background analysis of up to 75 s of audio for **BPM** (4-level Daubechies D4 DWT + autocorrelation), **musical key** (Krumhansl-Schmuckler), and a 12-bin **chromagram** accessible from the player format badge.
- **Full-window text selection & image copy:** browser-like text selection, Russian-layout `Ctrl+C`, and right-click image copy via an external Slint 1.19.1 patch repository (`adequateee/yamusic-slint-patch`).
- **Requirements & license:** a Yandex account is required for initial login (Yandex Plus for full Yandex tracks). Licensed under [GNU GPL-3.0-only](LICENSE). Not affiliated with Yandex or VK.
