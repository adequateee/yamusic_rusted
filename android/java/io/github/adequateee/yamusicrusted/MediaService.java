package io.github.adequateee.yamusicrusted;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ServiceInfo;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.SystemClock;

/** Плеер в шторке и на экране блокировки. Пока играет музыка, держит процесс на переднем плане. */
public class MediaService extends Service {
    static final int PLAY = 0, PAUSE = 1, NEXT = 2, PREV = 3, LIKE = 4, DISLIKE = 5;

    static native void action(int code);

    static native void seek(long ms);

    static native void volume(int level, int max);

    private static int lastLevel = -1, lastMax;

    private static final String CHANNEL = "playback";
    private static final int ID = 1;
    private static final Handler main = new Handler(Looper.getMainLooper());

    private static volatile boolean nativeReady;
    private static Context app;
    private static MediaSession session;
    private static Notification notification;
    private static MediaService running;
    private static Bitmap cachedArt;
    private static boolean playing;
    private static AudioFocusRequest focus;
    private static boolean resumeOnGain;
    private static BroadcastReceiver noisy;

    private static void safeVolume(int level, int max) {
        if (!nativeReady) {
            return;
        }
        try {
            volume(level, max);
        } catch (UnsatisfiedLinkError ignored) {
        }
    }

    // Кнопки меняют громкость STREAM_MUSIC и при погашенном экране.
    public static void readVolume(Context ctx) {
        if (ctx == null) {
            return;
        }
        AudioManager am = ctx.getApplicationContext().getSystemService(AudioManager.class);
        if (am == null) {
            return;
        }
        int max = am.getStreamMaxVolume(AudioManager.STREAM_MUSIC);
        int level = am.getStreamVolume(AudioManager.STREAM_MUSIC);
        if (max > 0 && (level != lastLevel || max != lastMax)) {
            lastLevel = level;
            lastMax = max;
            safeVolume(level, max);
        }
    }

    private static final Runnable watchVolume = new Runnable() {
        public void run() {
            if (app == null) {
                return;
            }
            readVolume(app);
            main.postDelayed(this, playing ? 400 : 1500);
        }
    };

    /** Вызывается из Rust после register_native_methods и установки PLAYER. */
    public static void markNativeReady() {
        nativeReady = true;
    }

    private static void safeAction(int code) {
        if (!nativeReady) {
            return;
        }
        try {
            action(code);
        } catch (UnsatisfiedLinkError ignored) {
        }
    }

    private static void safeSeek(long ms) {
        if (!nativeReady) {
            return;
        }
        try {
            seek(ms);
        } catch (UnsatisfiedLinkError ignored) {
        }
    }

    private static NotificationManager ensureChannel(Context ctx) {
        NotificationManager nm = ctx.getSystemService(NotificationManager.class);
        if (nm != null && nm.getNotificationChannel(CHANNEL) == null) {
            NotificationChannel ch = new NotificationChannel(CHANNEL, "Плеер", NotificationManager.IMPORTANCE_LOW);
            ch.setShowBadge(false);
            nm.createNotificationChannel(ch);
        }
        return nm;
    }

    private static void releaseFocusAndNoisy() {
        resumeOnGain = false;
        if (app != null) {
            if (focus != null) {
                AudioManager am = app.getSystemService(AudioManager.class);
                if (am != null) {
                    am.abandonAudioFocusRequest(focus);
                }
            }
            if (noisy != null) {
                try {
                    app.unregisterReceiver(noisy);
                } catch (IllegalArgumentException ignored) {
                }
                noisy = null;
            }
        }
    }

    /** Вызывается из Rust с любого потока. Декодирует обложку вне главного потока. */
    public static void update(final Context ctx, final String title, final String artist, final byte[] cover,
            final boolean coverChanged, final long duration, final long position, final boolean isPlaying,
            final boolean liked) {
        final Bitmap decodedArt = (coverChanged && cover != null)
                ? BitmapFactory.decodeByteArray(cover, 0, cover.length)
                : null;
        main.post(new Runnable() {
            public void run() {
                show(ctx.getApplicationContext(), title, artist, decodedArt, coverChanged, duration, position,
                        isPlaying, liked);
            }
        });
    }

    public static void hide() {
        main.post(new Runnable() {
            public void run() {
                main.removeCallbacks(watchVolume);
                if (running != null) {
                    running.stopForeground(STOP_FOREGROUND_REMOVE);
                    running.stopSelf();
                }
                if (app != null) {
                    NotificationManager nm = app.getSystemService(NotificationManager.class);
                    if (nm != null) {
                        nm.cancel(ID);
                    }
                }
                if (session != null) {
                    session.release();
                    session = null;
                }
                notification = null;
                cachedArt = null;
                playing = false;
                releaseFocusAndNoisy();
            }
        });
    }

    private static void show(Context ctx, String title, String artist, Bitmap decodedArt, boolean coverChanged,
            long duration, long position, boolean isPlaying, boolean liked) {
        app = ctx;
        if (session == null) {
            session = new MediaSession(ctx, "yamusic_rusted");
            main.removeCallbacks(watchVolume);
            main.post(watchVolume);
            session.setCallback(new MediaSession.Callback() {
                public void onPlay() { safeAction(PLAY); }
                public void onPause() { safeAction(PAUSE); }
                public void onStop() { safeAction(PAUSE); }
                public void onSkipToNext() { safeAction(NEXT); }
                public void onSkipToPrevious() { safeAction(PREV); }
                public void onSeekTo(long pos) { safeSeek(pos); }
                public void onCustomAction(String a, Bundle extras) {
                    if ("like".equals(a)) {
                        safeAction(LIKE);
                    } else if ("dislike".equals(a)) {
                        safeAction(DISLIKE);
                    }
                }
            });
            Intent open = ctx.getPackageManager().getLaunchIntentForPackage(ctx.getPackageName());
            if (open != null) {
                session.setSessionActivity(PendingIntent.getActivity(ctx, 0, open, PendingIntent.FLAG_IMMUTABLE));
            }
            session.setActive(true);
        }
        if (coverChanged) {
            cachedArt = decodedArt;
        }
        Bitmap art = cachedArt;
        MediaMetadata.Builder meta = new MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_TITLE, title)
                .putString(MediaMetadata.METADATA_KEY_ARTIST, artist)
                .putLong(MediaMetadata.METADATA_KEY_DURATION, duration);
        if (art != null) {
            meta.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, art);
        }
        session.setMetadata(meta.build());
        session.setPlaybackState(new PlaybackState.Builder()
                .setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE | PlaybackState.ACTION_PLAY_PAUSE
                        | PlaybackState.ACTION_SKIP_TO_NEXT | PlaybackState.ACTION_SKIP_TO_PREVIOUS
                        | PlaybackState.ACTION_SEEK_TO | PlaybackState.ACTION_STOP)
                .setState(isPlaying ? PlaybackState.STATE_PLAYING : PlaybackState.STATE_PAUSED, position,
                        isPlaying ? 1f : 0f, SystemClock.elapsedRealtime())
                .addCustomAction(new PlaybackState.CustomAction.Builder("dislike", "Не нравится",
                        R.drawable.ic_dislike).build())
                .addCustomAction(new PlaybackState.CustomAction.Builder("like", liked ? "Убрать из «Мне нравится»" : "Нравится",
                        liked ? R.drawable.ic_liked : R.drawable.ic_like).build())
                .build());

        NotificationManager nm = ensureChannel(ctx);
        // До Android 13 кнопки берутся из уведомления, а не из сессии.
        Notification.Builder b = new Notification.Builder(ctx, CHANNEL)
                .setSmallIcon(R.drawable.ic_star)
                .setContentTitle(title)
                .setContentText(artist)
                .setLargeIcon(art)
                .setVisibility(Notification.VISIBILITY_PUBLIC)
                .setShowWhen(false)
                .setOngoing(isPlaying)
                .addAction(button(ctx, R.drawable.ic_prev, "Предыдущий", PREV))
                .addAction(isPlaying ? button(ctx, R.drawable.ic_pause, "Пауза", PAUSE)
                        : button(ctx, R.drawable.ic_play, "Слушать", PLAY))
                .addAction(button(ctx, R.drawable.ic_next, "Следующий", NEXT))
                .addAction(button(ctx, liked ? R.drawable.ic_liked : R.drawable.ic_like, "Нравится", LIKE))
                .setStyle(new Notification.MediaStyle()
                        .setMediaSession(session.getSessionToken())
                        .setShowActionsInCompactView(0, 1, 2));
        PendingIntent contentIntent = session.getController().getSessionActivity();
        if (contentIntent != null) {
            b.setContentIntent(contentIntent);
        }
        notification = b.build();

        if (isPlaying && running == null) {
            try {
                ctx.startForegroundService(new Intent(ctx, MediaService.class));
            } catch (IllegalStateException ignored) {
                if (nm != null) {
                    nm.notify(ID, notification);
                }
            }
        } else if (isPlaying) {
            running.foreground();
        } else {
            if (running != null) {
                running.stopForeground(STOP_FOREGROUND_DETACH);
            }
            if (nm != null) {
                nm.notify(ID, notification);
            }
        }
        setPlaying(isPlaying);
    }

    private static Notification.Action button(Context ctx, int icon, String title, int code) {
        Intent i = new Intent(ctx, MediaService.class).setAction(String.valueOf(code));
        PendingIntent pi = PendingIntent.getForegroundService(ctx, code, i, PendingIntent.FLAG_IMMUTABLE);
        return new Notification.Action.Builder(android.graphics.drawable.Icon.createWithResource(ctx, icon), title, pi).build();
    }

    /** Фокус звука и «шумный» выход: звонок ставит паузу, выдернутые наушники тоже. */
    private static void setPlaying(boolean now) {
        if (now == playing || app == null) {
            return;
        }
        playing = now;
        AudioManager am = app.getSystemService(AudioManager.class);
        if (now) {
            resumeOnGain = false;
            if (focus == null) {
                focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                        .setAudioAttributes(new AudioAttributes.Builder()
                                .setUsage(AudioAttributes.USAGE_MEDIA)
                                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                                .build())
                        .setWillPauseWhenDucked(false)
                        .setOnAudioFocusChangeListener(new AudioManager.OnAudioFocusChangeListener() {
                            public void onAudioFocusChange(int change) {
                                if (change == AudioManager.AUDIOFOCUS_LOSS) {
                                    resumeOnGain = false;
                                    safeAction(PAUSE);
                                } else if (change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) {
                                    resumeOnGain = playing;
                                    safeAction(PAUSE);
                                } else if (change == AudioManager.AUDIOFOCUS_GAIN && resumeOnGain) {
                                    resumeOnGain = false;
                                    safeAction(PLAY);
                                }
                            }
                        }, main)
                        .build();
            }
            if (am != null) {
                am.requestAudioFocus(focus);
            }
            if (noisy == null) {
                noisy = new BroadcastReceiver() {
                    public void onReceive(Context c, Intent i) { safeAction(PAUSE); }
                };
                IntentFilter filter = new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY);
                if (Build.VERSION.SDK_INT >= 33) {
                    app.registerReceiver(noisy, filter, Context.RECEIVER_NOT_EXPORTED);
                } else {
                    app.registerReceiver(noisy, filter);
                }
            }
        } else if (!resumeOnGain) {
            if (am != null && focus != null) {
                am.abandonAudioFocusRequest(focus);
            }
        }
        if (!now && noisy != null) {
            try {
                app.unregisterReceiver(noisy);
            } catch (IllegalArgumentException ignored) {
            }
            noisy = null;
        }
    }

    private void startForegroundSafe(Notification n) {
        try {
            if (Build.VERSION.SDK_INT >= 29) {
                startForeground(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
            } else {
                startForeground(ID, n);
            }
        } catch (IllegalStateException ignored) {
            NotificationManager nm = getSystemService(NotificationManager.class);
            if (nm != null) {
                nm.notify(ID, n);
            }
        }
    }

    private void foreground() {
        if (notification == null) {
            return;
        }
        startForegroundSafe(notification);
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        running = this;
        if (notification == null || !nativeReady) {
            ensureChannel(this);
            Notification fallback = new Notification.Builder(this, CHANNEL)
                    .setSmallIcon(R.drawable.ic_star)
                    .setContentTitle("Яндекс Музыка")
                    .setShowWhen(false)
                    .build();
            startForegroundSafe(fallback);
            stopForeground(STOP_FOREGROUND_REMOVE);
            stopSelf();
            return START_NOT_STICKY;
        }
        String a = intent == null ? null : intent.getAction();
        int code = -1;
        if (a != null) {
            try {
                code = Integer.parseInt(a);
            } catch (NumberFormatException ignored) {
            }
        }
        // Система ждёт startForeground в ответ на startForegroundService, даже если это пауза.
        foreground();
        if (!playing && code != PLAY) {
            stopForeground(STOP_FOREGROUND_DETACH);
        }
        if (code >= 0) {
            safeAction(code);
        }
        return START_NOT_STICKY;
    }

    // Окно Slint поднимается раз на процесс, поэтому смахнутое приложение закрываем целиком.
    @Override
    public void onTaskRemoved(Intent root) {
        main.removeCallbacks(watchVolume);
        NotificationManager nm = getSystemService(NotificationManager.class);
        if (nm != null) {
            nm.cancel(ID);
        }
        stopForeground(STOP_FOREGROUND_REMOVE);
        if (session != null) {
            session.release();
            session = null;
        }
        playing = false;
        releaseFocusAndNoisy();
        android.os.Process.killProcess(android.os.Process.myPid());
    }

    @Override
    public void onDestroy() {
        main.removeCallbacks(watchVolume);
        if (running == this) {
            running = null;
        }
        releaseFocusAndNoisy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
