package com.dudusync.zapfaster;

import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.BitmapShader;
import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.Shader;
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

    static final int BG = 0xFF000000;
    static final int SURFACE = 0xFF202C33;
    static final int SURFACE_2 = 0xFF202C33;
    static final int TEXT = 0xFFECE5DD;
    static final int TEXT_DIM = 0xFF8696A0;
    static final int TEXT_MUTED = 0xFF8696A0;
    static final int GREEN = 0xFF00A884;
    static final int ACCENT = 0xFF1DAA61;
    static final int BUBBLE_IN = 0xFF202C33;
    static final int BUBBLE_OUT = 0xFF144D37;
    static final int BLUE = 0xFF53BDEB;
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

    public static final class CircleAvatar extends Drawable {
        private final Bitmap bitmap;
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);

        public CircleAvatar(Bitmap bitmap) {
            this.bitmap = bitmap;
            BitmapShader shader = new BitmapShader(bitmap, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP);
            paint.setShader(shader);
        }

        @Override public void draw(Canvas canvas) {
            Rect bounds = getBounds();
            float radius = Math.min(bounds.width(), bounds.height()) / 2f;
            BitmapShader shader = (BitmapShader) paint.getShader();
            if (shader != null) {
                float scale = (radius * 2f) / Math.min(bitmap.getWidth(), bitmap.getHeight());
                android.graphics.Matrix matrix = new android.graphics.Matrix();
                matrix.setScale(scale, scale);
                shader.setLocalMatrix(matrix);
            }
            canvas.drawCircle(bounds.centerX(), bounds.centerY(), radius, paint);
        }

        @Override public void setAlpha(int alpha) { paint.setAlpha(alpha); }
        @Override public void setColorFilter(ColorFilter filter) { paint.setColorFilter(filter); }
        @Override public int getOpacity() { return android.graphics.PixelFormat.TRANSLUCENT; }
    }

    public static final class Avatars {
        private static final java.util.Map<String, Bitmap> CACHE = new java.util.HashMap<>();
        private static final java.util.Map<String, Long> LAST_TRY = new java.util.HashMap<>();

        public static Bitmap get(String chatId) {
            synchronized (CACHE) { return CACHE.get(chatId); }
        }

        public static boolean requested(String chatId) {
            synchronized (LAST_TRY) {
                Long last = LAST_TRY.get(chatId);
                return last != null && System.currentTimeMillis() - last < 300_000L;
            }
        }

        public static void markRequested(String chatId) {
            synchronized (LAST_TRY) { LAST_TRY.put(chatId, System.currentTimeMillis()); }
        }

        public static void fetch(final Context context, final String chatId, final String url,
                                 final Runnable done) {
            synchronized (LAST_TRY) { LAST_TRY.remove(chatId); }
            new Thread(new Runnable() {
                @Override public void run() {
                    try {
                        java.net.HttpURLConnection connection =
                                (java.net.HttpURLConnection) new java.net.URL(url).openConnection();
                        connection.setConnectTimeout(5000);
                        connection.setReadTimeout(8000);
                        connection.setDoInput(true);
                        connection.connect();
                        int status = connection.getResponseCode();
                        if (status / 100 != 2) throw new java.io.IOException("HTTP " + status);
                        Bitmap raw = BitmapFactory.decodeStream(connection.getInputStream());
                        connection.disconnect();
                        if (raw == null) throw new java.io.IOException("empty image");
                        int side = Math.min(raw.getWidth(), raw.getHeight());
                        Bitmap cropped = Bitmap.createBitmap(raw,
                                (raw.getWidth() - side) / 2, (raw.getHeight() - side) / 2, side, side);
                        Bitmap small = Bitmap.createScaledBitmap(cropped, 96, 96, true);
                        synchronized (CACHE) { CACHE.put(chatId, small); }
                        java.io.File out = new java.io.File(context.getCacheDir(),
                                "avatar-" + Math.abs(chatId.hashCode()) + ".jpg");
                        java.io.OutputStream stream = new java.io.FileOutputStream(out);
                        small.compress(Bitmap.CompressFormat.JPEG, 82, stream);
                        stream.close();
                        new android.os.Handler(android.os.Looper.getMainLooper()).post(done);
                    } catch (Exception ignored) {
                    }
                }
            }, "avatar-loader").start();
        }
    }
}
