package com.dudusync.zapfaster;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.util.TypedValue;
import android.view.Gravity;
import android.widget.TextView;

import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;

final class Ui {
    private Ui() {}

    static final int BG = 0xFF080D0B;
    static final int SURFACE = 0xFF141D19;
    static final int SURFACE_2 = 0xFF1B2621;
    static final int TEXT = 0xFFEAF3EE;
    static final int TEXT_DIM = 0xFF9BB0A6;
    static final int TEXT_MUTED = 0xFF779187;
    static final int GREEN = 0xFF25D366;
    static final int BUBBLE_IN = 0xFF1B2621;
    static final int BUBBLE_OUT = 0xFF0E5C4A;
    static final int AMBER = 0xFFFFB74D;
    private static final int[] AVATAR = {
        0xFF2E7D6B, 0xFF3959A8, 0xFF8E4A7B, 0xFF6B6F3A,
        0xFF9A4C3A, 0xFF4A6E8E, 0xFF72598E, 0xFF3F7E5A,
    };

    static int dp(Context c, float value) {
        return Math.round(TypedValue.applyDimension(
                TypedValue.COMPLEX_UNIT_DIP, value, c.getResources().getDisplayMetrics()));
    }

    static int sp(Context c, float value) {
        return Math.round(TypedValue.applyDimension(
                TypedValue.COMPLEX_UNIT_SP, value, c.getResources().getDisplayMetrics()));
    }

    static Drawable rounded(int color, float radiusDp, Context c) {
        GradientDrawable drawable = new GradientDrawable();
        drawable.setShape(GradientDrawable.RECTANGLE);
        drawable.setColor(color);
        drawable.setCornerRadius(dp(c, radiusDp));
        return drawable;
    }

    static Drawable ripple(int color, float radiusDp, Context c) {
        return new RippleDrawable(
                ColorStateList.valueOf(0x2AFFFFFF),
                rounded(color, radiusDp, c),
                null);
    }

    static String time(long timestampSeconds) {
        try {
            return new SimpleDateFormat("HH:mm", Locale.getDefault())
                    .format(new Date(timestampSeconds * 1000L));
        } catch (Exception e) {
            return "";
        }
    }

    static String initial(String name) {
        if (name == null || name.trim().isEmpty()) return "?";
        return String.valueOf(name.trim().charAt(0)).toUpperCase(Locale.getDefault());
    }

    static int colorFor(String key) {
        if (key == null || key.isEmpty()) return AVATAR[0];
        return AVATAR[Math.abs(key.hashCode()) % AVATAR.length];
    }

    static TextView label(Context c, String text, float sizeSp, int color, boolean medium) {
        TextView view = new TextView(c);
        view.setText(text);
        view.setTextSize(TypedValue.COMPLEX_UNIT_SP, sizeSp);
        view.setTextColor(color);
        if (medium) {
            view.setTypeface(android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL));
        }
        view.setGravity(Gravity.CENTER_VERTICAL);
        return view;
    }
}
