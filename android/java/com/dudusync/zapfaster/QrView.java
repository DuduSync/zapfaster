package com.dudusync.zapfaster;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.RectF;
import android.util.AttributeSet;
import android.view.View;

/** Sharp, dependency-free QR renderer using the matrix produced by Rust. */
public class QrView extends View {
    private boolean[][] modules;
    private int size;
    private final Paint modulePaint = new Paint();
    private final Paint cardPaint = new Paint(Paint.ANTI_ALIAS_FLAG);

    public QrView(Context context) {
        super(context);
        modulePaint.setColor(0xFF0A1410);
        modulePaint.setAntiAlias(false);
        cardPaint.setColor(Color.WHITE);
    }

    public QrView(Context context, AttributeSet attrs) {
        super(context, attrs);
        modulePaint.setColor(0xFF0A1410);
        modulePaint.setAntiAlias(false);
        cardPaint.setColor(Color.WHITE);
    }

    public void setMatrix(String matrix) {
        if (matrix == null || matrix.isEmpty()) {
            modules = null;
            size = 0;
            invalidate();
            return;
        }
        String[] rows = matrix.trim().split("\\r?\\n");
        size = rows.length;
        if (size == 0) {
            modules = null;
            return;
        }
        modules = new boolean[size][rows[0].length()];
        for (int y = 0; y < size; y++) {
            String row = rows[y];
            for (int x = 0; x < Math.min(row.length(), modules[y].length); x++) {
                modules[y][x] = row.charAt(x) == '1';
            }
        }
        invalidate();
    }

    @Override
    protected void onMeasure(int widthSpec, int heightSpec) {
        int side = Ui.dp(getContext(), 146);
        setMeasuredDimension(side, side);
    }

    @Override
    protected void onDraw(Canvas canvas) {
        float radius = Ui.dp(getContext(), 14);
        float pad = Ui.dp(getContext(), 9);
        canvas.drawRoundRect(new RectF(0, 0, getWidth(), getHeight()), radius, radius, cardPaint);
        if (modules == null || size == 0) return;
        float span = getWidth() - 2 * pad;
        float module = span / size;
        for (int y = 0; y < size; y++) {
            for (int x = 0; x < modules[y].length; x++) {
                if (!modules[y][x]) continue;
                float left = pad + x * module;
                float top = pad + y * module;
                canvas.drawRect(left, top, left + module + 0.5f, top + module + 0.5f, modulePaint);
            }
        }
    }
}
