# Архитектура yamusic_rusted

Три крейта:

- **`yamusic_rusted`** (корень, `src/`) — десктоп для Windows и Linux: окно на Slint и всё, что связано с системой.
- **`yamusic-core`** (`crates/core/`) — всё, что не знает про окна: API Яндекс Музыки и VK Музыки, звуковой тракт, анализатор BPM/тональности, плеер, кэш, подбор обложек и настройки. Его же подключает Android.
- **`android/`** (`yamusic_rusted_android`) — клиент для Android. Ядро подключает по пути (`../crates/core`), но в корневой воркспейс не входит: у него свои профили сборки (`opt-level = "s"`), а `cargo test` на десктопе не тянет `jni`.

Ядро не зависит от Slint. Любая бизнес-логика, парсинг и расчёты живут в `crates/core` и покрываются юнит-тестами.

## Ядро: `crates/core/src`

```text
api/            клиент и модели Яндекс Музыки
  client.rs     HTTP, заголовки, ретраи
  types.rs      Track, Album, Playlist, Card… и разбор ответов
  auth.rs       OAuth и токены
  catalog.rs    альбомы, артисты, чарт, поиск, лирика
  collection.rs лайки, плейлисты, закрепы
  landing.rs    страницы из серверных блоков
  history.rs    история прослушиваний
  wave.rs       ротор «Моей волны», настройки волны, правила станций
  ynison.rs     синхронизация «где остановились» между устройствами
  links.rs      ссылки на music.yandex.ru и код плеера для вставки
  target.rs     ключи страниц: album:ID, artist:ID, playlist:UID:KIND
vk_api.rs       клиент VK Музыки (аудиозаписи, плейлисты, поиск, VK Микс, HLS/AES-128)
vk_auth.rs      QR-авторизация VK ID и 2FA/OTP
audio/          звуковой тракт
  stream.rs     скачивание с докачкой, decode.rs и flac.rs — декодеры
  ahead.rs      чтение наперёд, eq.rs — эквалайзер, fade.rs — затухания
  output.rs     вывод на устройство и TAP для визуализации
  analyze.rs    анализ BPM, музыкальной тональности (Krumhansl-Schmuckler) и хромаграммы
player/         движок воспроизведения
  mod.rs        Player, Cmd, Shared — внешний интерфейс плеера
  queue.rs      очередь, перемешивание, повтор, фильтр 18+
  wave_session.rs  сессия волны и фидбек прослушиваний
  trailer.rs    трейлер: отрывки по 12,5 с
  engine/       поток движка
    mod.rs      главный цикл, команды, анализ трека и VK Микс
    output.rs   устройство, громкость, кроссфейд, восстановление после сбоев
    flow.rs     переходы по очереди, волне и VK Миксу, позиция в Ynison
    loading.rs  загрузка (Яндекс + VK) и префетч следующего трека
    reactions.rs  лайки и дизлайки (Яндекс + VK) с записью на сервер по порядку
    tests.rs
data/           кэш, ассеты, обложки, скачивание
  net_store.rs  данные страниц (Яндекс + VK): сразу из кэша, свежие — в фоне
  images.rs     фоновая загрузка и декодирование картинок в RGBA
  covers.rs     подбор отсутствующих обложек треков VK (Яндекс Музыка / Deezer / iTunes)
  assets.rs     шрифты, иконки и словари из app.asar или с сайта
  save.rs, tags.rs  скачивание треков и теги ID3/FLAC
  palette.rs    палитра «Моей волны»
config.rs       настройки (config.json), адаптер секретов и лог
fmt.rs          склонения, разряды, время и даты
update.rs       проверка релизов на GitHub
```

## Десктоп: `src`

```text
main.rs         точка входа: один экземпляр, выбор рендерера, запуск окна
platform/       всё, что зависит от ОС, за PlatformHandles
  sys/          windows.rs и linux.rs: окна, Acrylic/glass, пути, автозапуск, диалоги
  secret.rs     токен: DPAPI на Windows, связка ключей на Linux
  smtc.rs, thumbbar.rs, tray.rs   медиапанель, кнопки на миниатюре и трей Windows
  mpris.rs      медиаклавиши Linux
  discord.rs    Rich Presence
  update.rs     замена exe на лету
gui/            связь Slint с ядром
  mod.rs        Ctx (общий контекст окна), run() и общие помощники
  state.rs      состояние интерфейса
  covers.rs     Slint-кэш обложек поверх data::images::Loader
  shell.rs      окно, масштаб, тема, иконки, трей, медиапанель, обновления
  nav.rs        переходы между страницами и история
  player_ui.rs  синхронизация плеера, анализатора, очереди, трейлера, эквалайзера и скачивания
  fullscreen.rs полноэкранный плеер и караоке
  menus.rs      контекстные меню
  modals.rs     авторизация (Яндекс и VK), переключение источника, настройки и профиль
  album_about.rs, keys.rs, playlist_cards.rs, scroll_memory.rs, track_about.rs, track_card.rs
  pages/        по файлу на страницу: wave, collection, list, artist, search, landing, history
i18n.rs         переводы интерфейса
sprites.rs      спрайт иконок и шрифты для Slint поверх data::assets
yandex_id.rs    окно входа через Яндекс ID
ui/             разметка Slint; models.slint — структуры и перечисления, state.slint — глобал App
```
