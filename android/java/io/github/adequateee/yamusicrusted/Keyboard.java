package io.github.adequateee.yamusicrusted;

import android.app.Activity;
import android.content.Context;
import android.os.Build;
import android.os.IBinder;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.inputmethod.InputMethodManager;

/** Надёжный показ и скрытие системной клавиатуры поверх NativeActivity. */
public final class Keyboard {
    private static final String SLINT_INPUT_CLASS = "dev.slint.android.SlintInputView";

    private Keyboard() {}

    public static void show(Activity activity) {
        if (activity == null) {
            return;
        }
        activity.runOnUiThread(() -> {
            View target = findInputView(activity);
            if (target == null) {
                return;
            }
            target.requestFocus();
            target.post(() -> {
                target.requestFocus();
                showIme(activity, target);
            });
            target.postDelayed(() -> {
                if (!isImeVisible(target)) {
                    target.requestFocus();
                    showIme(activity, target);
                }
            }, 60);
        });
    }

    public static void hide(Activity activity) {
        if (activity == null) {
            return;
        }
        activity.runOnUiThread(() -> {
            Window window = activity.getWindow();
            View target = findInputView(activity);
            if (Build.VERSION.SDK_INT >= 30) {
                WindowInsetsController c = target != null ? target.getWindowInsetsController() : null;
                if (c == null && window != null) {
                    c = window.getInsetsController();
                }
                if (c != null) {
                    c.hide(WindowInsets.Type.ime());
                }
            }
            InputMethodManager imm = (InputMethodManager) activity.getSystemService(Context.INPUT_METHOD_SERVICE);
            if (imm != null) {
                IBinder token = target != null ? target.getWindowToken() : null;
                if (token == null && window != null) {
                    token = window.getDecorView().getWindowToken();
                }
                if (token != null) {
                    imm.hideSoftInputFromWindow(token, 0);
                }
            }
        });
    }

    private static void showIme(Activity activity, View target) {
        boolean handled = false;
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController c = target.getWindowInsetsController();
            if (c == null && activity.getWindow() != null) {
                c = activity.getWindow().getInsetsController();
            }
            if (c != null) {
                c.show(WindowInsets.Type.ime());
                handled = true;
            }
        }
        InputMethodManager imm = (InputMethodManager) activity.getSystemService(Context.INPUT_METHOD_SERVICE);
        if (imm != null && (!handled || !isImeVisible(target))) {
            imm.showSoftInput(target, InputMethodManager.SHOW_IMPLICIT);
        }
    }

    private static boolean isImeVisible(View view) {
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsets insets = view.getRootWindowInsets();
            if (insets != null) {
                return insets.isVisible(WindowInsets.Type.ime());
            }
        }
        return false;
    }

    private static View findInputView(Activity activity) {
        Window window = activity.getWindow();
        if (window == null) {
            return null;
        }
        View decor = window.getDecorView();
        View exact = findByClassName(decor, SLINT_INPUT_CLASS);
        if (exact != null) {
            return exact;
        }
        View editor = findTextEditor(decor);
        if (editor != null) {
            return editor;
        }
        View focused = activity.getCurrentFocus();
        return focused != null ? focused : decor;
    }

    private static View findByClassName(View view, String className) {
        if (view == null) {
            return null;
        }
        if (className.equals(view.getClass().getName())) {
            return view;
        }
        if (view instanceof ViewGroup) {
            ViewGroup group = (ViewGroup) view;
            for (int i = 0; i < group.getChildCount(); i++) {
                View found = findByClassName(group.getChildAt(i), className);
                if (found != null) {
                    return found;
                }
            }
        }
        return null;
    }

    private static View findTextEditor(View view) {
        if (view == null) {
            return null;
        }
        if (view.onCheckIsTextEditor()) {
            return view;
        }
        if (view instanceof ViewGroup) {
            ViewGroup group = (ViewGroup) view;
            for (int i = 0; i < group.getChildCount(); i++) {
                View found = findTextEditor(group.getChildAt(i));
                if (found != null) {
                    return found;
                }
            }
        }
        return null;
    }
}
