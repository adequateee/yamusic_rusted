# Архитектура `yamusic_rusted`

Репозиторий состоит из трёх крейтов:

- **`yamusic_rusted`** (корень, `src/`, `ui/`) - десктопный клиент для Windows и Linux: окно на Slint + Skia и платформенные интеграции.
- **`yamusic-core`** (`crates/core/`) - платформонезависимое ядро без зависимости от Slint: API Яндекса и VK, звуковой тракт, разделение на 6 стемов (`stems`), анализатор BPM и тональности, кинетическая типографика (`kinetic`), движок плеера, кэш, офлайн-хранилище (`offline`), автодобор обложек и настройки. Подключается и в десктоп, и в Android.
- **`android/`** (`android/rust/` + `android/app/`) - клиент для Android на Kotlin + Jetpack Compose + Material 3 + Media3 + Coil 3 + Glance + WorkManager, связанный с `yamusic-core` через UniFFI-мост `android/rust` (`yamusic_rusted_android`, `cdylib`). В корневой workspace не входит (`exclude = ["android/rust"]`), чтобы у него были свои профили сборки и `cargo test` на десктопе не требовал NDK/JNI.

Вся бизнес-логика, парсинг и аудиообработка живут в `crates/core` и покрываются юнит-тестами.

## Ядро: `crates/core/src`

```text
api/               клиент и модели Яндекс Музыки
  client.rs        HTTP, заголовки, ретраи, таймауты
  types.rs         Track, Album, Playlist, Card и разбор ответов
  auth.rs          OAuth и токены
  catalog.rs       альбомы, артисты, чарт, поиск, лирика
  collection.rs    лайки, плейлисты, закрепы
  landing.rs       страницы из серверных блоков
  history.rs       история прослушиваний
  wave.rs          ротор «Моей волны», настройки волны, правила станций
  ynison.rs        синхронизация состояния, поиск устройств и перевод воспроизведения через Ynison
  ynison/          постоянная WebSocket-сессия Ynison (session.rs и тесты) и теневой пульт (remote.rs)
  links.rs         ссылки на music.yandex.ru и HTML-код плеера для вставки
  lrclib.rs        автоматический фолбэк синхронных LRC-текстов через lrclib.net
  target.rs        ключи страниц: album:ID, artist:ID, playlist:UID:KIND
vk_api/            клиент VK Музыки
  mod.rs           HTTP-вызовы, аудиозаписи, плейлисты, поиск, VK Микс и тесты
  types.rs         внутренние JSON-модели VK API и конвертеры в общие типы
  catalog.rs       профили исполнителей, альбомы, похожие артисты, подписка и тесты
  hls.rs           стриминг HLS (.m3u8), AES-128 и демуксинг MPEG-TS
vk_auth.rs         QR-авторизация VK ID и 2FA/OTP
audio/             звуковой тракт и DSP
  stream.rs        скачивание с докачкой, decode.rs и flac.rs - декодеры
  ahead.rs         чтение и ресемплинг наперёд (rubato 5.1)
  eq.rs            10-полосный эквалайзер
  fade.rs          стерео-выровненные затухания и кроссфейд
  meter.rs         lock-free детектор энергии, баса и ударов бита в реальном времени
  output.rs        вывод на аудиоустройство и TAP для визуализации
  analyze.rs       локальный анализ BPM, тональности (Krumhansl-Schmuckler) и хромаграммы
  recognize.rs     акустический отпечаток Shazam v5 (БПФ 2048, пики, CRC-32) и HTTP-клиент
  stft.rs          STFT/iSTFT на realfft для разделения на стемы
  stem_types.rs    типы, статусы и микс-состояние 6 стемов
  stems/           движок HTDemucs 6s
    mod.rs         константы, проверка установки, реэкспорт и тесты
    download.rs    HTTP Range-загрузчик из NuGet ZIP и модели с SHA-256
    infer.rs       инициализация ONNX Runtime, декодирование 44.1 кГц и инференс
    mixer.rs       буферы i16 и живой 6-канальный микшер StemMixerSource
    export.rs      атомарный экспорт стемов в 16-bit PCM WAV
player/            движок воспроизведения
  mod.rs           Player, Cmd, Shared - внешний интерфейс плеера
  queue.rs         очередь, перемешивание, повтор, фильтр 18+
  wave_session.rs  сессия волны и фидбек прослушиваний
  trailer.rs       трейлер: короткие отрывки треков
  engine/          поток движка
    mod.rs         главный цикл, команды, анализ трека и VK Микс
    output.rs      устройство, громкость, кроссфейд, восстановление после сбоев
    flow.rs        переходы по очереди, волне и VK Миксу
    mixed_wave.rs  микс волн Яндекса и VK: параллельная подгрузка, баланс и кросс-дедупликация
    loading.rs     загрузка (Яндекс + VK) и префетч следующего трека
    progress.rs    учёт и синхронизация прогресса воспроизведения
    reactions.rs   лайки и дизлайки (Яндекс + VK) с упорядоченной отправкой на сервер
    stems.rs       управление фоновым извлечением стемов, поколением и живым микшером
    ynison.rs      живая синхронизация очереди/статуса/громкости и перевод устройств (с изоляцией VK)
    tests.rs       юнит-тесты движка
data/              кэш, ассеты, обложки, скачивание
  net_store.rs     данные страниц (Яндекс + VK): сразу из кэша, свежие в фоне
  images.rs        фоновая загрузка, дисковый кэш и декодирование картинок в RGBA
  covers.rs        подбор отсутствующих обложек треков VK (Яндекс Музыка -> Deezer -> iTunes)
  offline.rs       локальная офлайн-библиотека (аудио, обложки, атомарный index.json)
  overrides.rs     гибкая подмена треков (внешние HTTPS-манифесты v1/v2, локальные файлы, VK-фолбэк)
  assets.rs        шрифты, иконки и словари из app.asar или с сайта
  save.rs, tags.rs скачивание треков (Яндекс и VK) и теги ID3/FLAC
  palette.rs       палитра «Моей волны»
kinetic/           движок кинетической типографики (общий для десктопа и Android)
  mod.rs           интерполированные часы, камера, вспышки, ViewportMode и тесты
  layouts.rs       38 процедурных типографических композиций с портретной адаптацией
  transitions.rs   22 стиля входа слов и ухода предыдущей строки
config.rs          настройки (config.json), запечатывание секретов и лог
fmt.rs             склонения, разряды, время и даты
update.rs          проверка релизов на GitHub
```

## Десктоп: `src` и `ui`

```text
main.rs            точка входа: один экземпляр, выбор рендерера, запуск окна (`--tray`)
platform/          зависимости от ОС за PlatformHandles
  sys/             windows.rs и linux.rs: окна, Acrylic/glass, пути, автозапуск, диалоги
  audio_capture.rs захват системного звука (WASAPI Loopback / parec) и микрофона для распознавания
  secret.rs        хранение токенов: DPAPI на Windows, Secret Service на Linux
  smtc.rs          системная медиа-панель Windows (SMTC) с передачей обложек в PNG
  thumbbar.rs      кнопки управления на миниатюре окна в панели задач Windows
  volume_keys.rs   глобальный перехват колеса и клавиш громкости на Windows (WH_KEYBOARD_LL)
  tray.rs          иконка и меню системного трея Windows
  tray_linux.rs    иконка и меню системного трея Linux (StatusNotifierItem через ksni/zbus)
  mpris.rs         медиаклавиши и метаданные MPRIS D-Bus на Linux
  discord.rs       Discord Rich Presence по локальному IPC
  update.rs        потоковое скачивание, проверка SHA-256 и замена exe на лету
gui/               связь Slint с ядром
  mod.rs           Ctx (контекст окна), run() и общие помощники
  callbacks.rs     регистрация обработчиков меню, поиска, стемов, эквалайзера и списков
  state.rs         состояние интерфейса
  covers.rs        Slint-кэш обложек с вытеснением поверх data::images::Loader
  shell.rs         окно, масштаб, тема, glass, иконки, трей, медиапанель, обновления
  nav.rs           переходы между страницами и история
  overrides_ui.rs  управление источниками замен и локальными подменами в настройках и меню
  player_ui.rs     синхронизация плеера, стемов, анализатора, очереди, EQ и скачивания
  fullscreen.rs    полноэкранный плеер, синхронный текст, управление смещением и адаптер к core::kinetic
  menus.rs         контекстные меню
  modals.rs        авторизация (Яндекс и VK), переключение источника, настройки и профиль
  album_about.rs, keys.rs, playlist_cards.rs, scroll_memory.rs, track_about.rs, track_card.rs
  pages/           по модулю на страницу: wave, collection, list, artist, search, landing, history
  wave_layout.rs   конструктор экрана «Моя волна»: пресеты, позиции и стили блоков
i18n.rs            переводы интерфейса (ru, en, uz, kk)
sprites.rs         спрайт иконок и шрифты для Slint поверх data::assets
yandex_id.rs       окно входа через Яндекс ID
ui/                разметка Slint (models.slint, state.slint, theme.slint, popups.slint, stems_popup.slint, kinetic.slint, kinetic_settings.slint, wave_editor.slint, playerbar.slint и др.)
assets/fonts/      встроенные OFL-шрифты кинетики с кириллицей (KineticOutline, KineticDisplay)
```

## Android: `android/rust` и `android/app`

```text
android/rust/src/
  lib.rs              JNI-инициализация ndk-context, KeystoreBridge, init_app, sample rate
  auth_bridge.rs      авторизация Яндекс (device code) и VK (QR/auth_url/OTP)
  player_bridge.rs    синглтон Player, PlayerObserver, очередь, реакции, Ynison, лирика/LRCLIB, кэш треков
  catalog_bridge.rs   главная, поиск, коллекция, страницы Яндекс/VK, колесо и настройки волны, история
  kinetic_bridge.rs   кадры и настройки yamusic_core::kinetic с aspect_ratio
  settings_bridge.rs  настройки, 10-полосный EQ (live + пресеты), проверка обновлений GitHub
  offline_bridge.rs   офлайн-библиотека, скачивание, воспроизведение offline:, экспорт в temp
  overrides_bridge.rs настройки подмен, обновление манифестов и локальные замены файлов
  recognize_bridge.rs распознавание PCM 16 кГц (Shazam v5)
  bin/uniffi-bindgen.rs   генератор Kotlin-биндингов (под фичей bindgen)

android/app/src/main/java/io/github/adequateee/yamusicrusted/
  App.kt              инициализация ndk-context, ядра, Coil 3 (VkCoverLookupFetcher) и репозиториев
  MainActivity.kt     edge-to-edge Compose host, MediaController, тема/язык, deep link recognize
  core/               NativeBridge, KeystoreSecrets, PlayerRepository, CatalogRepository,
                      SettingsRepository, OfflineRepository, OverridesRepository, SleepTimerManager, CoverImageLoader
  media/              MusicLibraryService (Media3), RustPlayerAdapter, AudioFocusController, AutoBrowseTree
  offline/            DownloadWorker (WorkManager), MediaStoreExporter (Scoped Storage)
  audio/              MicRecorder (AudioRecord 16 кГц моно для распознавания)
  widget/             PlayerGlanceWidget (4x1/4x2), WaveQuickGlanceWidget (2x2), ActionCallbacks, WidgetUpdater
  ui/
    theme/            YaMusicTheme (токены), AppIcons (векторные иконки бара и дизлайка), WaveBackground (AGSL RuntimeShader + Canvas fallback)
    navigation/       AppNavHost (NavigationBar / NavigationRail, полноэкранный оверлей плеера)
    wave/             WaveScreen, WaveSettingsSheet
    player/           FullPlayerScreen, MicroClipBackground (Media3 ExoPlayer), QueueSheet, LyricsView, KineticCanvas, KineticSettingsSheet, PlayerSheets
    pages/            HomeFeedScreen, SearchScreen, CollectionScreen, TrackListScreen,
                      ArtistScreen, HistoryScreen, OfflineScreen, RecognizeScreen, PageCommon
    components/       MiniPlayerBar, TrackRow, MediaCard, TrackContextSheet, QuickPlayerSheet, CoverArt
    auth/             AuthScreen (Яндекс Custom Tabs, VK QR/auth_url/OTP)
    settings/         SettingsScreen, OverridesSettingsSection, EqScreen
```
