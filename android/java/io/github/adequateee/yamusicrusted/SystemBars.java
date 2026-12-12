package io.github.adequateee.yamusicrusted;

import android.app.Activity;
import android.os.Build;
import android.view.WindowInsetsController;

/** Цвет значков статус-бара и навигации поверх приложения. */
public final class SystemBars {
    private SystemBars() {}

    /** Тёмные значки над светлым экраном, светлые над тёмным. */
    public static void setLight(Activity activity, boolean light) {
        if (Build.VERSION.SDK_INT < 30 || activity == null) {
            return;
        }
        activity.runOnUiThread(() -> {
            if (activity.getWindow() == null) {
                return;
            }
            WindowInsetsController c = activity.getWindow().getInsetsController();
            if (c == null) {
                return;
            }
            int mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            c.setSystemBarsAppearance(light ? mask : 0, mask);
        });
    }
}
