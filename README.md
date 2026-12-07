<div align="center">

<img src="icons/logo.png" width="88" height="88" alt="Яндекс Музыка">&nbsp;&nbsp;&nbsp;<img src="icons/vk-logo.png" width="88" height="88" alt="VK Музыка">

# Яндекс Музыка Rusted · Kitsune Edition

**Неофициальный клиент Яндекс Музыки и VK Музыки на Rust: нативный интерфейс без Electron (~65 МБ памяти в простое против ~850 МБ), VK Микс, автопоиск обложек и локальный анализатор BPM/тональности.**

[![Релиз](https://img.shields.io/github/v/release/adequateee/yamusic_rusted?label=%D1%80%D0%B5%D0%BB%D0%B8%D0%B7&color=ffd60a&labelColor=1c1c1f)](https://github.com/adequateee/yamusic_rusted/releases/latest)
![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-2b2b30?labelColor=1c1c1f)
![Linux сборка из исходников](https://img.shields.io/badge/Linux-%D0%B8%D0%B7%20%D0%B8%D1%81%D1%85%D0%BE%D0%B4%D0%BD%D0%B8%D0%BA%D0%BE%D0%B2-2b2b30?labelColor=1c1c1f)
[![GPL-3.0](https://img.shields.io/badge/%D0%BB%D0%B8%D1%86%D0%B5%D0%BD%D0%B7%D0%B8%D1%8F-GPL--3.0-2b2b30?labelColor=1c1c1f)](LICENSE)

[Что добавлено в форке](#что-добавлено-в-форке) ·
[Основные возможности](#основные-возможности) ·
[Установка](#установка) ·
[Приватность](#приватность-и-токены) ·
[Сборка](#сборка-из-исходников) ·
[English](#english)

</div>

<br>

**Яндекс Музыка Rusted** (`v1.1.0 (Kitsune)`) — самостоятельная сборка на Rust (форк [yamusic-rs](https://github.com/SpolzerMod/yamusic-rs)) с использованием [Slint](https://slint.dev) и [Skia](https://skia.org) (программный рендер на CPU без Chromium и видеокарты). В отличие от официального Electron-клиента (7 процессов и ~850 МБ ОЗУ), десктопное приложение собирается в один исполняемый файл (`~28,2 МБ` на Windows) и работает в одном процессе.

> [!IMPORTANT]
> Это неофициальный клиент. Проект не связан с Яндексом и ВКонтакте и не поддерживается ими. Все права на названия и товарные знаки принадлежат их владельцам.
> Для входа обязателен **аккаунт Яндекса** (для полных треков Яндекса нужна подписка Плюс); **VK Музыка** подключается в приложении дополнительно как второй источник музыки.

---

## Что добавлено в форке

- **Два источника в одном окне — Яндекс Музыка и VK Музыка:** переключатель **Яндекс / VK** внизу боковой панели. В режиме VK меняются логотип сверху (**«VK Музыка / rusted»**) и монохромная иконка пункта **«VK Микс»**; разделы Яндекса («Для вас и Тренды», «Концерты», «Книги и подкасты») скрываются.
- **Авторизация VK по QR-коду:** вход через QR-код приложения ВКонтакте и ввод 6-значного кода подтверждения (если VK запрашивает дополнительное подтверждение), без встроенного браузера и WebView2.
- **VK Микс, коллекция и навигация:**
  - бесконечный поток **VK Микс** (`audio.getStreamMixAudios` с переходом на перемешанные `audio.getRecommendations` и защитой от повторов);
  - поиск по VK, «Мне нравится», свои и добавленные плейлисты VK, закрепление выбранных VK-плейлистов в левую боковую панель (через кнопку на странице плейлиста или ПКМ по карточке);
  - тексты песен VK через `audio.getLyrics` (синхронизированные и обычные, с поиском фолбека в Яндексе, если у VK текст отсутствует);
  - переход на страницу исполнителя в Яндекс Музыке по клику на имя артиста у трека VK.
- **Автодобор недостающих обложек VK:**
  - для треков VK без обложки — цепочка **Яндекс Музыка → Deezer → iTunes** с очисткой лишних тегов вроде `(Slowed + Reverb)`, `(Remix)`, `(feat. …)`, `[vk.com/…]` и проверкой совпадения артиста и названия;
  - на диск сохраняются **только шаблоны URL** (`vk-covers.json`, максимум 5 000 записей, кэш промахов 7 дней), сами картинки живут в том же LRU-кэше `16 МБ` RAM (`8 МБ` в режиме «Лёгкий»);
  - функцию можно включать/выключать в настройках (**«Искать обложки для VK»**).
- **Локальный анализатор BPM, тональности и хромаграммы:**
  - при старте воспроизведения фоновый поток декодирует до 75 с трека в моно 22,05 кГц (результат кэшируется в памяти до 128 треков) и считает темп (**BPM**: 4-уровневый DWT Daubechies D4 + огибающие полос + автокорреляция), **тональность** по алгоритму **Крумхансла–Шмуклера (Krumhansl–Schmuckler)** и 12-полосную **хромаграмму** (`C..B`);
  - клик по формату звука в нижней панели (`FLAC`, `MP3 320`, `AAC`) открывает карточку **«Анализ аудио»** с параметрами потока, BPM, тональностью и диаграммой хромаграммы.
- **Громкость колесом мыши:** прокрутка колеса меняет громкость при наведении на кнопку динамика в нижней панели, в мини-плеере (а также над всей его плашкой) и на экране «Моей волны / VK Микс».
- **Версия сборки (`v1.1.0 (Kitsune)`):** выводится в овальной плашке в правом нижнем углу и в пункте «Настройки → О приложении».

---

## Основные возможности

- «Моя волна» с колесом вайбов и настройками, «Для вас и Тренды», «Концерты», «Книги и подкасты», чарт, поиск, история прослушиваний и коллекция Яндекса.
- Страницы исполнителей, альбомов, лейблов и плейлистов; создание и редактирование своих плейлистов.
- Полноэкранный плеер с очередью и синхронным текстом песни.
- Настройка качества звука («Превосходное» / lossless FLAC в MP4, «Оптимальное», «Экономичное»), декодирование через `symphonia` (MP3, AAC/HLS, FLAC), плавный переход (кроссфейд) и 10-полосный эквалайзер с пресетами.
- Скачивание треков Яндекс Музыки с обложкой и тегами ID3/FLAC (по умолчанию в `Музыка\Яндекс Музыка`, на Linux в `~/Музыка/Яндекс Музыка`; для VK-треков скачивание не используется).
- Светлая и тёмная темы, стеклянный фон (Acrylic на Windows 11), режим «Лёгкий» без анимаций, настраиваемые горячие клавиши, мини-плеер поверх окон, статус в Discord, автозапуск и системный трей на Windows (на Linux — медиаклавиши и виджет через MPRIS D-Bus, без трея).
- Локализация интерфейса (`ru`, `en`, `uz`, `kk`) при наличии установленного официального клиента (`app.asar`); без него интерфейс на русском.
- Встроенная проверка обновлений из релизов этого форка (`adequateee/yamusic_rusted`) с проверкой размера и `SHA-256` перед заменой `yamusic_rusted.exe` (можно отключить в настройках).

---

## Установка

### Windows (10 / 11 x64)

1. Скачайте `yamusic_rusted.exe` со страницы [последнего релиза](https://github.com/adequateee/yamusic_rusted/releases/latest) или соберите из исходников.
2. Положите exe в удобную папку и запустите (установщик не требуется).
3. Войдите в Яндекс по коду на [ya.ru/device](https://ya.ru/device). После этого при желании переключите тумблер внизу боковой панели на **VK** и отсканируйте QR-код приложением ВКонтакте.

> [!NOTE]
> У exe нет коммерческой цифровой подписи, поэтому Windows SmartScreen может показать предупреждение при первом запуске («Подробнее» → «Выполнить в любом случае»). Контрольная сумма SHA-256 приведена на странице релиза.

**Где лежат данные:**
- На Windows: `%APPDATA%\yamusic_rusted` (`config.json`, `vk-covers.json`, `log.txt`, кэш шрифтов/иконок и потоковые временные файлы).
- На Linux: настройки и логи в `~/.config/yamusic_rusted`, кэш обложек и ассетов в `~/.cache/yamusic_rusted`.

**Запуск сразу в трей (Windows):** `yamusic_rusted.exe --tray`.

---

## Приватность и токены

- **Хранение токенов:** токены Яндекса и VK шифруются средствами Windows (**DPAPI**) или системной связкой ключей на Linux (Secret Service) и не хранятся на диске в открытом виде.
- **Сетевые обращения:**
  - Яндекс Музыка: `api.music.yandex.net`, `oauth.yandex.ru`, `yandex.ru`, `yandex.net`, `ya.ru`;
  - VK Музыка: `api.vk.ru`, `oauth.vk.ru`, `vk.ru` и медиа-серверы аудио/обложек VK (`*.vkuseraudio.net`, `*.userapi.com` и адреса из ответа VK API);
  - автодобор обложек VK (отключается в настройках): передаёт только имя артиста и название трека в поиск Яндекс Музыки, `api.deezer.com` и `itunes.apple.com`;
  - проверка обновлений (отключается в настройках): `api.github.com` (`adequateee/yamusic_rusted/releases/latest`);
  - Discord Rich Presence (отключается в настройках): работает локально через IPC; сторонней телеметрии нет.

---

## Сборка из исходников

Нужен **Rust 1.92+** (`rustup update stable`).

### Windows

Нужны **Visual Studio Build Tools** (компонент «Разработка классических приложений на C++» + Windows SDK для `rc.exe`):

```powershell
git clone https://github.com/adequateee/yamusic_rusted
cd yamusic_rusted
cargo test --bin yamusic_rusted
cargo build --release
```

Готовый файл: `target\release\yamusic_rusted.exe`.

### Linux (сборка из исходников)

```bash
sudo apt install build-essential pkg-config libasound2-dev libfontconfig1-dev libfreetype-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libx11-dev libx11-xcb-dev libxcursor-dev libxi-dev libxrandr-dev
git clone https://github.com/adequateee/yamusic_rusted
cd yamusic_rusted
cargo build --release
```

Готовый файл: `target/release/yamusic_rusted`.

---

## Структура проекта

| Модуль | Назначение |
| --- | --- |
| `src/main.rs` | Точка входа, контроль одного экземпляра, выбор рендерера `skia-software`. |
| `src/gui.rs`, `src/gui/` | Связь интерфейса Slint (`ui/*.slint`) с движком, страницы, хоткеи и история. |
| `src/api.rs`, `src/client.rs`, `src/auth.rs`, `src/ynison.rs` | Клиент API Яндекс Музыки, авторизация по коду, синхронизация состояния (Ynison). |
| `src/vk_auth.rs`, `src/vk_api.rs` | QR-авторизация VK ID (+ 6-значный код), API VK Музыки, VK Микс, HLS/MP3 стриминг, тексты. |
| `src/player.rs`, `src/decode.rs`, `src/ahead.rs`, `src/eq.rs`, `src/fade.rs`, `src/output.rs`, `src/stream.rs` | Аудиодвижок, декодер `symphonia`, потоковый буфер, кроссфейд, эквалайзер и вывод звука. |
| `src/analyze.rs` | Локальный расчёт BPM (4-уровневый DWT Db4 + автокорреляция), хромаграммы (STFT) и тональности (Krumhansl–Schmuckler). |
| `src/covers.rs`, `src/images.rs` | Добор недостающих обложек VK (`Яндекс → Deezer → iTunes`), кэш URL и LRU-кэш изображений в ОЗУ. |
| `src/net.rs`, `src/landing.rs`, `src/history.rs`, `src/palette.rs` | Сетевой кэш страниц, блоки лендинга, история и цвета обложек. |
| `src/assets.rs`, `src/i18n.rs`, `src/yandex_id.rs` | Шрифты, иконки и переводы из `app.asar` или веб-версии Яндекса. |
| `src/save.rs`, `src/flac.rs`, `src/tags.rs` | Сохранение треков Яндекса с тегами ID3/FLAC. |
| `src/sys/`, `src/tray.rs`, `src/smtc.rs`, `src/mpris.rs` | Интеграция с Windows/Linux, трей, SMTC и MPRIS. |
| `src/config.rs`, `src/secret.rs`, `src/discord.rs`, `src/update.rs` | Настройки, шифрование токенов, Discord Rich Presence и автообновление из релизов GitHub. |

---

## Лицензия и благодарности

Проект основан на исходном коде [SpolzerMod/yamusic-rs](https://github.com/SpolzerMod/yamusic-rs) (Copyright © 2026 Spolzer).
Код распространяется под лицензией [GNU GPL 3.0](LICENSE). Исходный векторный логотип `icons/app.svg` содержит элементы логотипа Rust ([CC-BY 4.0](https://creativecommons.org/licenses/by/4.0/)).

---

## English

**Yandex Music Rusted · Kitsune Edition** is a lightweight unofficial **Yandex Music + VK Music** desktop client written in Rust (Slint + CPU Skia), originally forked from [SpolzerMod/yamusic-rs](https://github.com/SpolzerMod/yamusic-rs). It builds as a single ~28.2 MB Windows executable without Chromium/Electron overhead.

- **Requirements:** a Yandex account is required for the initial login (Yandex Plus for full Yandex tracks); VK Music can be connected on top as a second source. Prebuilt binaries target Windows (`yamusic_rusted.exe`), while Linux builds from source (`cargo build --release`).
- **VK Music integration:** Yandex / VK source switcher, VK QR login (+ 6-digit OTP), endless **VK Mix**, sidebar VK playlist pins, VK/Yandex lyrics, artist lookup on Yandex Music, and missing VK cover resolution via `Yandex → Deezer → iTunes` (`vk-covers.json` URL cache).
- **Audio analyzer:** background analysis on the decoded track buffer showing **BPM** (Daubechies D4 DWT + autocorrelation), **musical key** (Krumhansl–Schmuckler), and a 12-bin **chromagram** when clicking the audio format badge (`FLAC`, `MP3 320`, `AAC`) in the player bar.
- **License:** [GNU GPL v3](LICENSE). Not affiliated with or endorsed by Yandex or VK.
