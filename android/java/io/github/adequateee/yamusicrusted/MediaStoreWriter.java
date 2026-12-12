package io.github.adequateee.yamusicrusted;

import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.net.Uri;
import android.os.Build;
import android.provider.MediaStore;
import java.io.FileInputStream;
import java.io.InputStream;
import java.io.OutputStream;

/** Сохранение скачанных аудиофайлов в общую «Музыку» через MediaStore (Android 10+). */
public final class MediaStoreWriter {
    private MediaStoreWriter() {}

    /** Возвращает null при успехе или текст ошибки. */
    public static String save(Context ctx, String srcPath, String relDir, String displayName, String mimeType) {
        if (Build.VERSION.SDK_INT < 29) {
            return "MediaStore RELATIVE_PATH требует Android 10+";
        }
        ContentResolver cr = ctx.getContentResolver();
        ContentValues values = new ContentValues();
        values.put(MediaStore.Audio.Media.DISPLAY_NAME, displayName);
        values.put(MediaStore.Audio.Media.MIME_TYPE, mimeType);
        values.put(MediaStore.Audio.Media.RELATIVE_PATH, relDir);
        values.put(MediaStore.Audio.Media.IS_PENDING, 1);

        Uri uri = cr.insert(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, values);
        if (uri == null) {
            return "MediaStore.insert вернул null";
        }
        try (InputStream in = new FileInputStream(srcPath);
             OutputStream out = cr.openOutputStream(uri, "w")) {
            if (out == null) {
                cr.delete(uri, null, null);
                return "openOutputStream вернул null";
            }
            byte[] buf = new byte[64 * 1024];
            int n;
            while ((n = in.read(buf)) > 0) {
                out.write(buf, 0, n);
            }
            out.flush();
        } catch (Exception e) {
            try {
                cr.delete(uri, null, null);
            } catch (Exception ignored) {
            }
            return e.getMessage() != null ? e.getMessage() : e.toString();
        }
        ContentValues done = new ContentValues();
        done.put(MediaStore.Audio.Media.IS_PENDING, 0);
        try {
            cr.update(uri, done, null, null);
        } catch (Exception e) {
            return e.getMessage() != null ? e.getMessage() : e.toString();
        }
        return null;
    }
}
